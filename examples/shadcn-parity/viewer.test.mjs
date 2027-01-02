import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { collectSources } from './build-viewer-sources.mjs';
import { stampBuild } from './stamp-build.mjs';
import { componentExample } from './viewer-source.mjs';
import { catalogueFile, digest, extractPage, textsFile, textsReport } from './generate-viewer-examples.mjs';
import { linkUrl, parseText, rowTexts } from './viewer-texts.mjs';
import { documented, documentationLinks, paneUrls, pendingExamples, viewerState } from './viewer.mjs';

const readJson = file => JSON.parse(readFileSync(new URL(file, import.meta.url), 'utf8'));
const entries = readJson('./viewer-catalogue.json');
const ids = entries.map(({ id }) => id);

test('sidebar follows the alphabetical Base UI index, with Button Group inside Button', () => {
  const labels = entries.map(({ label }) => label);
  assert.deepEqual(labels, [...labels].sort((a, b) => a.localeCompare(b, 'en')));
  assert.equal(new Set(ids).size, ids.length);
  assert.equal(ids.length, 65);
  assert.equal(ids[0], 'accordion');
  assert.equal(ids.at(-1), 'typography');
  assert.equal(ids.includes('button-group'), false);
  assert.ok(readJson('./viewer-button-rows.json').some(row => row.id === 'button-group'));
  assert.ok(['attachment', 'bubble', 'marker', 'message'].every(id => ids.includes(id)));
});

test('the pinned index gives the sidebar, with acronyms and without Button Group and Form', () => {
  const pages = [...ids, 'button-group', 'form'].reverse();
  assert.deepEqual(JSON.parse(catalogueFile(JSON.stringify({ pages }))), entries);
  assert.equal(entries.find(entry => entry.id === 'input-otp').label, 'Input OTP');
});

test('every selection and theme targets the same component in three live panes', () => {
  for (const component of ids) {
    for (const theme of ['light', 'dark']) {
      const params = new URLSearchParams({ component, theme, viewport: 'narrow' });
      const state = viewerState(params, ids);
      assert.deepEqual(state, { component, theme, viewport: 'narrow' });
      const [dom, reference, webgpu] = paneUrls(state).map(url => new URL(url, 'https://parity.invalid/'));
      assert.equal(dom.pathname, '/mikui.html');
      const liveReference = [...documented, 'select', 'table'].includes(component);
      assert.equal(reference.pathname, liveReference ? '/viewer-reference/index.html' : '/shadcn.html');
      assert.equal(webgpu.pathname, '/webgpu.html');
      for (const pane of [dom, reference, webgpu]) {
        assert.deepEqual(Object.fromEntries(pane.searchParams), { component, theme });
      }
    }
    for (const [, url] of documentationLinks(component)) {
      assert.equal(new URL(url).origin, 'https://ui.shadcn.com');
    }
  }
  assert.equal(viewerState(new URLSearchParams('component=button-group'), ids).component, 'button');
  assert.equal(viewerState(new URLSearchParams('component=conversation'), ids).component, 'message');
});

test('documentation links name each upstream page by its component', () => {
  const base = 'https://ui.shadcn.com/docs/components/base/';
  assert.deepEqual(documentationLinks('accordion'), [['Accordion', base + 'accordion']]);
  assert.deepEqual(documentationLinks('button'), [['Button', base + 'button'], ['Button Group', base + 'button-group']]);
  for (const { id, label } of entries) assert.equal(documentationLinks(id)[0][0], label);
});

test('a documented component shows what its rows share, without their examples', () => {
  const examples = {
    'x/a': { rust: { Example: 'a', Recipe: 'first' }, ref: { Example: 'a', Component: 'c' } },
    'x/b': { rust: { Example: 'b', Recipe: 'second', Editor: 'e' }, ref: { Example: 'b' } },
  };
  assert.deepEqual(componentExample(examples, 'x', [{ id: 'a' }, { id: 'b' }]),
    { rust: { Recipe: 'first', Editor: 'e' }, ref: { Component: 'c' } });
  const collected = collectSources().examples;
  for (const component of documented) {
    assert.equal(collected[component], undefined);
    const { rust, ref } = componentExample(collected, component, readJson(`./viewer-${component}-rows.json`));
    assert.ok(Object.keys(rust).length && Object.keys(ref).length, component);
  }
});

test('each build gets a new address and only the ten newest are kept', t => {
  const dir = mkdtempSync(join(tmpdir(), 'mikui-stamp-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, 'pane.html'), 'pane');
  const stamps = Array.from({ length: 12 }, (_, i) => {
    const stamp = stampBuild(dir, { now: 1_000_000 + i });
    assert.deepEqual(JSON.parse(readFileSync(join(dir, 'dist/build.json'), 'utf8')), { stamp });
    return stamp;
  });
  assert.equal(new Set(stamps).size, 12);
  assert.deepEqual(readdirSync(join(dir, 'dist/b')).sort(), stamps.slice(2));
  const link = join(dir, 'dist/b', stamps.at(-1));
  assert.equal(readlinkSync(link), '../..');
  assert.equal(realpathSync(link), realpathSync(dir));
  assert.equal(readFileSync(join(link, 'pane.html'), 'utf8'), 'pane');
  // A clock that went backwards must not remove the build it just made.
  const earlier = stampBuild(dir, { now: 1 });
  assert.ok(existsSync(join(dir, 'dist/b', earlier)));
  assert.equal(readdirSync(join(dir, 'dist/b')).length, 10);
  assert.equal(existsSync(join(dir, 'dist/build.json.tmp')), false);
});

test('unrecognised URL settings fall back to Button in light desktop mode', () => {
  assert.deepEqual(viewerState(new URLSearchParams('component=invalid&theme=invalid&viewport=invalid'), ids), {
    component: 'button', theme: 'light', viewport: 'desktop',
  });
});

test('Radio Group uses the documented route in all three panes', () => {
  assert.ok(documented.includes('radio-group'));
  assert.deepEqual(paneUrls({component: 'radio-group', theme: 'dark'}), [
    './mikui.html?component=radio-group&theme=dark',
    './viewer-reference/index.html?component=radio-group&theme=dark',
    './webgpu.html?component=radio-group&theme=dark',
  ]);
});

test('Button rows are unique and have room for the shared title inset', () => {
  const rows = readJson('./viewer-button-rows.json');
  assert.equal(rows.length, 15);
  assert.equal(new Set(rows.map(({ id }) => id)).size, rows.length);
  assert.equal(rows.reduce((height, row) => height + row.height, 0), 1760);
  assert.ok(rows.every(({ label, height }) => label.length > 0 && height >= 100));
});

test('source excerpts are exact slices of the build inputs, including each Button row', () => {
  const { examples, sources } = collectSources();
  const inputs = new Map();
  for (const { path, line, code } of Object.values(sources)) {
    if (!inputs.has(path)) inputs.set(path, readFileSync(new URL('../../' + path, import.meta.url), 'utf8').split('\n'));
    assert.equal(inputs.get(path).slice(line - 1, line - 1 + code.split('\n').length).join('\n'), code);
    assert.ok(code.trim().length);
  }
  for (const { id } of readJson('./viewer-button-rows.json')) {
    const { rust, ref } = examples['button/' + id];
    const example = sources[rust.Example];
    assert.equal(example.path, 'examples/shadcn-parity/src/viewer_button_examples.rs');
    const [signature, ...body] = example.code.split('\n');
    assert.match(signature, new RegExp('^pub fn ' + id.replaceAll('-', '_') + '\\(.*\\) -> mikui::\\w+ \\{$'));
    assert.match(body[0], /^    use mikui::/);
    const code = body.join('\n');
    assert.doesNotMatch(code, /\b(?:button|icon_button|with_icon|svg_source|pair)\(|pub\(super\)|super::|crate::|::\*/);
    assert.doesNotMatch(code, /\.variant\((?!ButtonVariant::)|\.loading\((?!ButtonIconPosition::)|\.size\((?!ButtonSize::|size\)|icon_size\))/);
    assert.ok(sources[ref.Example].path.includes('viewer-reference/examples/button-'));
    assert.ok(sources[ref.Example].code.includes(id === 'as-link' ? 'buttonVariants(' : '<Button'));
    for (const label of ['DOM styles', 'DOM renderer', 'WebGPU renderer', 'Size metrics']) {
      assert.ok(sources[rust[label]].path.startsWith('crates/'));
    }
  }
  for (const component of documented) {
    for (const { id } of readJson(`./viewer-${component}-rows.json`)) {
      const row = examples[component + '/' + id];
      assert.ok(row, component + '/' + id);
      assert.ok(sources[row.rust.Example].code.length);
      assert.ok(sources[row.ref.Example].code.length);
    }
  }
  for (const { id } of readJson('./viewer-date-picker-rows.json')) {
    const { rust } = examples['date-picker/' + id];
    const bindings = sources[rust['Picker bindings']].code;
    assert.match(bindings, /fn mount_pickers\(/);
    assert.match(bindings, /fn mount_canvas_pickers\(/);
  }
  for (const [id, { rust, ref }] of Object.entries(examples)) {
    if (!id.includes('/')) assert.ok(sources[rust.Example].code.includes('"' + id + '" =>'));
    for (const key of [...Object.values(rust), ...Object.values(ref)]) assert.ok(sources[key], key);
  }
});

test('an example with a file of its own is shown whole', () => {
  const { examples, sources } = collectSources();
  let files = 0;
  for (const component of documented) {
    const folder = `src/viewer_${component.replaceAll('-', '_')}/`;
    if (!existsSync(new URL(folder, import.meta.url))) continue;
    for (const { id } of readJson(`./viewer-${component}-rows.json`)) {
      const name = id.replaceAll('-', '_');
      const file = new URL(folder + name + '.rs', import.meta.url);
      if (!existsSync(file)) continue;
      const { path, code } = sources[examples[component + '/' + id].rust.Example];
      assert.equal(path, 'examples/shadcn-parity/' + folder + name + '.rs');
      assert.equal(code, readFileSync(file, 'utf8').trimEnd());
      assert.ok(code.startsWith('use mikui::'), path);
      assert.match(code, new RegExp(`^pub fn ${name}\\(`, 'm'));
      files += 1;
    }
  }
  assert.ok(files > 0);
});

test('the interactive Mik/ui viewer has no capture styles or Button-specific CSS', () => {
  const read = path => readFileSync(new URL(path, import.meta.url), 'utf8');
  assert.doesNotMatch(read('./src/viewer.rs'), /\(true\b|parity-/);
  assert.doesNotMatch(read('./viewer-layout.css'), /button|\.btn|data-slot|color:|radius:|!important/i);
  assert.doesNotMatch(read('../../crates/web/styles.css'), /button-(?:demo|sample)-/);
  assert.doesNotMatch(read('../../crates/graphics/src/walker.rs'), /button-(?:demo|sample)-/);
});

test('live and pending examples account for the pinned upstream examples in their original order', () => {
  const { pages } = readJson('./viewer-examples.json');
  assert.deepEqual(Object.keys(pages), ids);
  assert.ok(Object.keys(pendingExamples).every(component => documented.includes(component)));
  const { sources, examples } = collectSources();
  for (const component of documented) {
    const rows = readJson(`./viewer-${component}-rows.json`);
    const used = rows.map(row => {
      const path = sources[examples[component + '/' + row.id].ref.Example].path;
      return path.split('/').pop().replace(/\.tsx$/, '');
    });
    const pending = (pendingExamples[component] ?? []).map(({id, label}) => {
      assert.ok(label, component + '/' + id);
      assert.equal(examples[component + '/' + id], undefined, component + '/' + id);
      return component + '-' + id;
    });
    assert.deepEqual(used, pages[component].filter(example => !pending.includes(example)), component);
    assert.deepEqual(pending, pages[component].filter(example => !used.includes(example)), component);
  }
});

test('Popover shows the shared implementation and pinned code for every row', () => {
  const rows = readJson('./viewer-popover-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'basic', 'alignments', 'form', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['popover/' + id];
    assert.match(sources[rust.Example].code, new RegExp('fn ' + id + '\\('));
    assert.doesNotMatch(sources[rust.Example].code, /\.(?:class|width|style)\(/);
    assert.match(sources[rust.Trigger].code, /Popover::with_trigger/);
    assert.equal(sources[rust['Popover parts']].path, 'crates/core/src/components/popover/content.rs');
    assert.equal(sources[rust['Popover recipe']].path, 'crates/style/src/popover.rs');
    assert.equal(sources[rust['Headless behavior']].path, 'crates/core/src/headless/popover.rs');
    assert.ok(sources[ref.Example].path.endsWith('/examples/popover-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/popover.tsx'));
    if (id === 'demo' || id === 'form') {
      assert.match(sources[rust.Editor].code, /TextField::new/);
      assert.match(sources[rust.Example].code, /reset_fields_on_open/);
      assert.match(sources[rust['DOM editor initialization']].code, /write_text_field_selection/);
      assert.ok(sources[ref.Input].path.endsWith('/ui/input.tsx'));
    }
    if (id === 'rtl') {
      assert.match(sources[rust.Example].code, /InlineStart/);
      assert.ok(sources[ref['Language selector']].path.endsWith('/language-selector.tsx'));
    }
  }
});

test('Progress exposes the live timer, shared controls, recipes and pinned examples', () => {
  const rows = readJson('./viewer-progress-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'label', 'controlled', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['progress/' + id];
    const sample = sources[rust.Example].code;
    assert.ok(sample.includes('fn ' + id + '('));
    assert.doesNotMatch(sample, /\.(?:class|width_percent|style)\(/);
    assert.equal(sources[rust['Progress parts']].path, 'crates/core/src/components/progress/composed.rs');
    assert.equal(sources[rust['Progress recipe']].path, 'crates/style/src/progress.rs');
    assert.equal(sources[rust['Headless behavior']].path, 'crates/core/src/headless/progress.rs');
    assert.ok(sources[ref.Example].path.endsWith('/examples/progress-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/progress.tsx'));
    if (id === 'demo') {
      assert.match(sample, /value_after/);
      for (const host of ['DOM', 'WebGPU']) assert.match(sources[rust[host + ' timer']].code, /DelayedTick/);
    } else if (id === 'controlled') {
      assert.match(sample, /Slider::new/);
      assert.match(sources[rust.Binding].code, /set_controlled_value/);
      assert.match(sources[rust['Slider parts']].code, /ViewEvent::Drag/);
      assert.ok(sources[ref.Slider].path.endsWith('/ui/slider.tsx'));
      assert.ok(sources[ref['Original scalar example']].path.endsWith('/upstream/progress-controlled.tsx'));
      assert.match(sources[ref.Example].code, /sliderValue/);
    } else if (id === 'rtl') {
      assert.match(sample, /arabic_digits/);
      assert.ok(sources[ref['Language selector']].path.endsWith('/language-selector.tsx'));
    }
  }
});

test('Questionnaire exposes all pinned forms, shared control behavior and notification sources', () => {
  const rows = readJson('./viewer-questionnaire-rows.json');
  assert.deepEqual(rows.map(({id}) => id), [
    'demo', 'multiple', 'freeform', 'skip', 'shortcuts', 'validation', 'controlled',
    'resume', 'conditional', 'navigation-state', 'progress', 'animated', 'card', 'dialog',
  ]);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['questionnaire/' + id];
    const sample = sources[rust.Example].code;
    assert.ok(sample.includes('fn ' + id.replaceAll('-', '_') + '('));
    assert.match(sample, /Questionnaire::new/);
    assert.doesNotMatch(sample, /\.(?:class|size|style)\(/);
    assert.equal(sources[rust.Builder].path, 'crates/core/src/components/questionnaire.rs');
    assert.equal(sources[rust['Questionnaire parts']].path, 'crates/core/src/components/questionnaire/parts.rs');
    assert.equal(sources[rust['Questionnaire binding']].path, 'crates/core/src/components/questionnaire/input.rs');
    assert.equal(sources[rust['Headless behavior']].path, 'crates/core/src/headless/questionnaire.rs');
    assert.equal(sources[rust['Keyboard behavior']].path, 'crates/core/src/headless/questionnaire/keyboard.rs');
    assert.equal(sources[rust['Accessibility semantics']].path, 'crates/core/src/headless/questionnaire/semantics.rs');
    assert.equal(sources[rust['Questionnaire recipe']].path, 'crates/style/src/questionnaire.rs');
    assert.equal(sources[rust['DOM input']].path, 'crates/web/src/render/view_input.rs');
    assert.equal(sources[rust['WebGPU input']].path, 'crates/web/src/canvas/view_input.rs');
    assert.ok(sources[ref.Example].path.endsWith('/examples/questionnaire-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/questionnaire.tsx'));
    assert.ok(sources[ref['Form and keyboard behavior']].path.endsWith('/vendor/shadcn-react/questionnaire/use-questionnaire-root.ts'));
    assert.match(sources[ref['Toast host']].code, /questionnaire.*<Toaster /);
    assert.match(sources[rust['Submission notification']].code, /notify\(/);
    if (id === 'resume') {
      assert.match(sample, /default_checked\(true\)/);
      assert.match(sample, /Saved answers restored/);
    } else if (id === 'validation') {
      assert.match(sample, /Public answers need enough context/);
      assert.ok(sources[ref.Card].path.endsWith('/ui/card.tsx'));
    } else if (id === 'shortcuts') {
      assert.ok(sources[ref['Native Select']].path.endsWith('/ui/native-select.tsx'));
      assert.ok(sources[rust['Select API and parts']].path.endsWith('/select.rs'));
    } else if (id === 'dialog') {
      assert.ok(sources[ref.Dialog].path.endsWith('/ui/dialog.tsx'));
      assert.ok(sources[rust['DOM overlay']].path.endsWith('/render/overlay.rs'));
      assert.ok(sources[rust['WebGPU overlay']].path.endsWith('/canvas/overlay.rs'));
    }
  }
});

test('Radio Group exposes the live parts, recipe and shared locale examples', () => {
  const rows = readJson('./viewer-radio-group-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'description', 'choice-card', 'fieldset', 'disabled', 'invalid', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['radio-group/' + id];
    assert.match(sources[rust.Example].code, new RegExp('fn ' + id.replaceAll('-', '_') + '\\('));
    assert.equal(sources[rust['Radio Group parts']].path, 'crates/core/src/components/radio_group/fields.rs');
    assert.equal(sources[rust['Headless behavior']].path, 'crates/core/src/headless/radio_group.rs');
    assert.equal(sources[rust['Radio Group recipe']].path, 'crates/style/src/radio_group.rs');
    assert.equal(sources[rust['DOM input']].path, 'crates/web/src/render/view_input.rs');
    assert.equal(sources[rust['WebGPU input']].path, 'crates/web/src/canvas/view_input.rs');
    assert.ok(sources[ref.Example].path.endsWith('/examples/radio-group-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/radio-group.tsx'));
    if (id === 'demo') {
      assert.ok(sources[ref.Label].path.endsWith('/ui/label.tsx'));
    } else {
      assert.ok(sources[ref.Field].path.endsWith(id === 'rtl' ? '/ui/field-rtl.tsx' : '/ui/field.tsx'));
    }
    if (id === 'description' || id === 'rtl') {
      assert.match(sources[rust['Spacing labels']].code, /const SPACING/);
      assert.match(sources[rust['Spacing labels']].code, /const ENGLISH/);
      assert.match(sources[rust['Spacing examples']].code, /fn spacing\(/);
    } else {
      assert.equal(rust['Spacing labels'], undefined);
      assert.equal(rust['Spacing examples'], undefined);
    }
    if (id === 'rtl') {
      assert.match(sources[rust['Language direction']].code, /fn localized_with_query/);
      assert.match(sources[rust['Preserve spacing on language change']].code, /fn query_with_spacing/);
      assert.ok(sources[ref['Language selector']].path.endsWith('/language-selector.tsx'));
    }
  }
});

test('Pagination maps each row to its production links, field and upstream template', () => {
  const rows = readJson('./viewer-pagination-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'simple', 'icons-only', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['pagination/' + id];
    assert.match(sources[rust.Example].code, new RegExp('fn ' + id.replaceAll('-', '_') + '\\('));
    assert.doesNotMatch(sources[rust.Example].code, /\.(?:class|size|style)\(/);
    assert.equal(sources[rust['Pagination parts']].path, 'crates/core/src/components/pagination/links.rs');
    assert.match(sources[rust['Headless links']].code, /struct Destination/);
    // An outline link's colours in dark: the variant, its measured module, the value.
    assert.match(sources[rust['Button colors']].code, /measured_colors!\(measured_link, variant, dark\)/);
    assert.match(sources[rust['Button color mapping']].code, /"outline" => Variant::Outline/);
    assert.match(sources[rust['Button color mapping']].code, /themed\(\$measured::root_fill\(/);
    assert.equal(sources[rust['Generated link values']].path, 'crates/style/src/measured/shadcn_nova/button_link.rs');
    assert.match(sources[rust['Generated link values']].code, /fn root_fill[\s\S]*?\(Variant::Outline, false, false\) => Paint::Themed \{[^}]*dark: Color::/);
    assert.equal(sources[rust['Pagination recipe']].path, 'crates/style/src/pagination.rs');
    assert.ok(sources[ref.Example].path.endsWith('/examples/pagination-' + id + '.tsx'));
    assert.match(sources[ref.Component].code, /aria-current/);
    if (id === 'icons-only') {
      assert.match(sources[rust['Page size field']].code, /Field::new/);
      assert.match(sources[rust['Select API and parts']].code, /pub struct Select/);
      assert.match(sources[rust['Select list']].code, /pub fn list_placement/);
      assert.equal(sources[rust['Generated list values']].path, 'crates/style/src/measured/shadcn_nova/select_list.rs');
      assert.ok(sources[ref.Select].path.endsWith('/ui/select.tsx'));
    }
    if (id === 'rtl') {
      assert.match(sources[rust.Example].code, /السابق/);
      assert.ok(sources[ref['Language selector']].path.endsWith('/language-selector.tsx'));
    }
  }
});

test('Navigation Menu exposes the shared builder, behavior, presentation and pinned examples', () => {
  const component = 'navigation-menu';
  const rows = readJson('./viewer-navigation-menu-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples[component + '/' + id];
    assert.match(sources[rust['Shared menu']].code, /NavigationMenu::new/);
    assert.doesNotMatch(sources[rust['Shared menu']].code, /\.(?:class|size|style)\(/);
    assert.equal(sources[rust['Navigation parts']].path, 'crates/core/src/components/navigation_menu.rs');
    assert.match(sources[rust['Navigation input']].code, /key_visible/);
    assert.match(sources[rust['Headless navigation']].code, /fn key_visible/);
    assert.equal(sources[rust['Navigation recipe']].path, 'crates/style/src/navigation_menu.rs');
    assert.ok(sources[ref.Component].path.endsWith('/ui/navigation-menu.tsx'));
    assert.match(sources[ref.Component].code, /@base-ui\/react\/navigation-menu/);
    if (id === 'rtl') assert.match(sources[rust.Translations].code, /HEBREW/);
  }
});

test('Native Select exposes the real browser control, recipe and localized reference', () => {
  const component = 'native-select';
  const rows = readJson('./viewer-native-select-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'groups', 'disabled', 'invalid', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples[component + '/' + id];
    assert.equal(sources[rust['Select API and parts']].path, 'crates/core/src/components/select.rs');
    assert.equal(sources[rust['Headless selection']].path, 'crates/core/src/headless/select.rs');
    assert.equal(sources[rust['Select recipe']].path, 'crates/style/src/native_select.rs');
    assert.match(sources[rust['DOM native select']].code, /create_element\("select"\)/);
    assert.ok(sources[ref.Component].path.endsWith('/ui/native-select.tsx'));
    assert.match(sources[ref.Component].code, /<select\b/);
  }
  const {ref} = examples[component + '/rtl'];
  assert.ok(sources[ref['Language selector']].path.endsWith('/language-selector.tsx'));
  assert.match(sources[ref['Reference frame']].code, /dir=\{dir\}/);
});

test('Message Scroller shows sources for all eleven pinned rows', () => {
  const component = 'message-scroller';
  const rows = readJson('./viewer-message-scroller-rows.json');
  assert.equal(rows.length, 11);
  assert.equal(pendingExamples[component], undefined);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples[component + '/' + id];
    const paths = Object.values(rust).map(key => sources[key].path);
    assert.ok(paths.includes('crates/core/src/components/message_scroller.rs'));
    assert.ok(paths.includes('crates/core/src/headless/message_scroller.rs'));
    assert.ok(paths.includes('crates/style/src/message_scroller.rs'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/rhea/message-scroller.tsx'));
    assert.ok(sources[ref['Scroller parts']].path.endsWith('/vendor/shadcn-react/message-scroller/components.tsx'));
  }
  for (const id of ['demo', 'previous-context', 'streaming', 'animation']) {
    const {rust, ref} = examples[component + '/' + id];
    assert.equal(sources[rust['Chat controls']].path, 'crates/core/src/components/message_scroller/chat.rs');
    assert.equal(sources[rust['Chat state']].path, 'crates/core/src/headless/message_scroller/chat.rs');
    assert.match(sources[rust['View events and delayed ticks']].code, /pub struct DelayedTick/);
    assert.equal(sources[rust['DOM timer routing']].path, 'crates/web/src/render/view_input.rs');
    assert.equal(sources[rust['WebGPU timer routing']].path, 'crates/web/src/canvas/view_input.rs');
    assert.match(sources[rust['WebGPU timer routing']].code, /DelayedTick/);
    assert.ok(sources[ref['Local stream']].path.endsWith('/vendor/shadcn-helpers/core/stream.ts'));
    assert.ok(sources[ref['Stream event lowering']].path.endsWith('/vendor/shadcn-helpers/core/lower.ts'));
    if (id !== 'animation') {
      assert.match(sources[rust['Scripted transcript']].code, /^fn scripted_chat\(/);
      assert.ok(sources[ref['Read-only composer']].path.endsWith('/ui/rhea/input-group.tsx'));
    }
  }
  const context = examples[component + '/previous-context'];
  assert.equal(sources[context.rust['Context controls']].path, 'crates/core/src/components/message_scroller/context.rs');
  assert.equal(sources[context.rust['Slider recipe']].path, 'crates/style/src/slider.rs');
  assert.ok(sources[context.ref['Peek slider']].path.endsWith('/ui/rhea/slider.tsx'));
  const animation = examples[component + '/animation'];
  assert.equal(sources[animation.rust['Motion controls']].path, 'crates/core/src/components/message_scroller/motion.rs');
  assert.equal(sources[animation.rust['Motion state']].path, 'crates/core/src/headless/message_scroller/motion.rs');
  assert.match(sources[animation.rust['Motion presentation']].code, /^pub struct PaintMotion/);
  assert.equal(sources[animation.rust['DOM motion projection']].path, 'crates/web/src/render/view_geometry.rs');
  assert.equal(sources[animation.rust['WebGPU motion projection']].path, 'crates/graphics/src/walker.rs');
  assert.ok(sources[animation.ref['Preset select']].path.endsWith('/ui/rhea/select.tsx'));
  assert.ok(sources[animation.ref['Animation presets']].path.endsWith('/message-animations.ts'));
  const anchoring = examples[component + '/anchoring'];
  const groupChat = examples[component + '/group-chat'];
  for (const {rust} of [anchoring, groupChat]) {
    assert.equal(sources[rust['Turn controls']].path, 'crates/core/src/components/message_scroller/turns.rs');
  }
  assert.ok(sources[anchoring.ref.Empty].path.endsWith('/ui/rhea/empty.tsx'));
  assert.ok(sources[anchoring.ref['Animated messages']].path.endsWith('/ui/rhea/message-animated.tsx'));
  assert.ok(sources[anchoring.ref['Anchor role toggle group']].path.endsWith('/ui/rhea/toggle-group.tsx'));
  assert.equal(sources[groupChat.rust['DOM paints']].path, 'crates/web/src/render/element_presentation.rs');
  assert.equal(sources[groupChat.rust['WebGPU paints']].path, 'crates/graphics/src/walker/preformatted.rs');
  assert.ok(sources[groupChat.ref.Marker].path.endsWith('/ui/rhea/marker.tsx'));
  assert.ok(sources[groupChat.ref['Reset tooltip']].path.endsWith('/ui/rhea/tooltip.tsx'));
  const opening = examples[component + '/opening-position'].ref;
  const openingRust = examples[component + '/opening-position'].rust;
  assert.ok(sources[opening['Opening position tabs']].path.endsWith('/ui/rhea/tabs.tsx'));
  assert.equal(sources[openingRust['Headless tabs']].path, 'crates/core/src/headless/tabs.rs');
  const history = examples[component + '/load-history'].ref;
  const historyRust = examples[component + '/load-history'].rust;
  for (const rust of [openingRust, historyRust]) {
    assert.equal(sources[rust['Scroller controls']].path, 'crates/core/src/components/message_scroller/controls.rs');
  }
  assert.ok(sources[history.Marker].path.endsWith('/ui/rhea/marker.tsx'));
  assert.ok(sources[history['Reset tooltip']].path.endsWith('/ui/rhea/tooltip.tsx'));
  assert.match(sources[history['Toast host']].code, /message-scroller.*<Toaster /);
  assert.ok(sources[history['Static transcript builder']].path.endsWith('/message-scroller-chat.ts'));
});

test('example sources separate headless transitions from style recipes and runtime storage', () => {
  const { sources, examples } = collectSources();
  const read = path => readFileSync(new URL('../../' + path, import.meta.url), 'utf8');
  for (const component of ['accordion', 'alert', 'badge', 'button', 'carousel', 'code-block', 'collapsible', 'data-table', 'drawer', 'dropdown-menu', 'empty', 'field', 'hover-card', 'menubar']) {
    const module = component.replaceAll('-', '_');
    for (const { id } of readJson(`./viewer-${component}-rows.json`)) {
      const row = examples[component + '/' + id];
      const paths = Object.values(row.rust).map(key => sources[key].path);
      assert.ok(paths.includes('crates/style/src/' + module + '.rs'), component + '/' + id);
      if (['accordion', 'carousel', 'code-block', 'data-table', 'drawer', 'dropdown-menu', 'menubar'].includes(component)) {
        const model = 'crates/core/src/headless/' + ({drawer:'surface', 'dropdown-menu':'menu'}[component] ?? module) + '.rs';
        assert.ok(paths.includes(model), component + '/' + id);
        assert.doesNotMatch(read(model), /mikui_style::|mikui_(graphics|web|layout)::|\.class\("/);
      }
    }
  }
  for (const file of ['canvas.rs', 'render.rs', 'canvas/view_input.rs', 'render/view_input.rs']) {
    assert.doesNotMatch(read('crates/web/src/' + file), /\b(?:carousel|code_block|data_table|dropdown_menu|DropdownMenu)\b/i, file);
  }
  for (const file of ['crates/runtime/src/lib.rs', 'crates/runtime/src/tree.rs', 'crates/runtime/src/props.rs', 'crates/layout/src/flex.rs']) {
    assert.doesNotMatch(read(file), /\b(?:carousel|code_block|data_table|dropdown_menu|DropdownMenu|CarouselState|CodeContent|TableBinding|ButtonMetrics|AlertPalette|BadgePalette)\b/, file);
  }
});

test('Drawer sources include the active recipes and keep presentation out of the samples', () => {
  const { sources, examples } = collectSources();
  const read = path => readFileSync(new URL('../../' + path, import.meta.url), 'utf8');
  const sample = read('examples/shadcn-parity/src/viewer_drawer.rs').split('#[cfg(')[0];
  assert.doesNotMatch(sample, /\.(?:class|nova|rhea|recipe|set_presentation)\(|mikui_style::|set_property\(/);
  for (const {id} of readJson('./viewer-drawer-rows.json')) {
    const {rust, ref} = examples['drawer/' + id];
    const code = key => sources[key].code;
    assert.match(code(rust['DOM theme selection']), /data-mikui-accent/);
    assert.match(code(rust['WebGPU accent']), /button_default_idle_fill/);
    assert.match(code(rust['Overlay behavior']), /fn reconcile\(/);
    assert.match(sources[ref.Component].path, /ui\/rhea\/drawer\.tsx$/);
    if (id === 'demo') assert.match(code(ref.Options), /RadioGroupItem/);
    if (id === 'dialog') assert.match(code(ref.Dialog), /DialogContent/);
  }
  for (const file of ['web/src/render/overlay.rs', 'web/src/canvas/overlay.rs',
    'graphics/src/walker/fixed_layers.rs', 'runtime/src/view_geometry.rs', 'layout/src/flex.rs']) {
    const production = read('crates/' + file).split('#[cfg(test)]')[0];
    assert.doesNotMatch(production, /\b(?:DropdownMenu|dropdown_menu|Drawer|drawer|RadioCards|radio_cards|nova|rhea)\b/, file);
  }
});

test('Dropdown Menu shows the actual recipes, routing and reference for every row', () => {
  const {sources, examples} = collectSources();
  const sample = readFileSync(new URL('./src/viewer_dropdown_menu.rs', import.meta.url), 'utf8');
  assert.doesNotMatch(sample, /\.(?:class|nova|rhea|recipe|set_presentation)\(|mikui_style::|set_property\(/);
  for (const {id} of readJson('./viewer-dropdown-menu-rows.json')) {
    const {rust, ref} = examples['dropdown-menu/' + id];
    assert.match(sources[rust['Actions and selection']].code, /\.select_with_checks/);
    assert.match(sources[rust['Menu recipe']].code, /nested_elevation/);
    assert.match(sources[rust['WebGPU layout']].code, /overlay::place/);
    assert.match(sources[rust['DOM anchor']].code, /overlay::place/);
    assert.ok(sources[ref.Example].path.endsWith('/dropdown-menu-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/dropdown-menu' + (id === 'rtl' ? '-rtl' : '') + '.tsx'));
  }
});

test('Menubar exposes the shared actions, actual trigger parts and pinned sources', () => {
  const {sources, examples} = collectSources();
  const sample = readFileSync(new URL('./src/viewer_menubar.rs', import.meta.url), 'utf8');
  assert.doesNotMatch(sample, /\.(?:class|nova|rhea|recipe|set_presentation)\(|mikui_style::|set_property\(/);
  for (const {id} of readJson('./viewer-menubar-rows.json')) {
    const {rust, ref} = examples['menubar/' + id];
    assert.match(sources[rust['Menubar API']].code, /pub fn dropdown/);
    assert.match(sources[rust['Trigger and panel composition']].code, /bind_trigger_group/);
    assert.match(sources[rust['Roving focus']].code, /RovingBar/);
    assert.match(sources[rust['Actions and selection']].code, /\.select_with_checks/);
    assert.match(sources[rust['Menubar recipe']].code, /pub fn menubar/);
    assert.match(sources[rust['WebGPU surface']].code, /ExpandedFill/);
    assert.ok(sources[ref.Example].path.endsWith('/menubar-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/menubar.tsx'));
    assert.ok(sources[ref['Dropdown primitives']].path.endsWith('/ui/dropdown-menu-rtl.tsx'));
  }
  assert.match(sources[examples['menubar/demo'].rust.document_menu].code, /incognito/);
  assert.match(sources[examples['menubar/rtl'].rust.Translations].code, /HEBREW/);
  assert.match(sources[examples['menubar/icons'].rust['Icon paths']].code, /SETTINGS/);
});

test('Hover Card repeats the pinned profile and exposes physical and logical sides', () => {
  const {sources,examples} = collectSources();
  const preview=examples['hover-card/demo'];
  assert.equal(preview.ref.Example,examples['hover-card/basic'].ref.Example);
  assert.match(sources[preview.rust.Profile].code, /@nextjs/);
  const rtl=examples['hover-card/rtl'];
  assert.match(sources[rtl.rust['Physical and logical sides']].code, /InlineStart/);
  assert.match(sources[rtl.rust.Timing].code, /open_delay/);
  assert.match(sources[rtl.ref.Example].code, /inline-start/);
});

test('Field exposes the composition, recipe and real bindings for every pinned example', () => {
  const {sources,examples} = collectSources();
  const sample = readFileSync(new URL('./src/viewer_field.rs', import.meta.url), 'utf8');
  // The two classes the reference's own examples set.
  assert.doesNotMatch(sample, /mikui_style::|set_presentation|set_property|\.(?:nova|rhea|recipe)\(|\.class\("(?!(?:w-full flex flex-col items-center|w-fit)")/);
  for (const {id} of readJson('./viewer-field-rows.json')) {
    const {rust,ref} = examples['field/' + id];
    assert.match(sources[rust['Field parts']].code, /impl LowerToTree for Field/);
    if (id === 'switch') {
      assert.equal(sources[rust.switch].path, 'crates/core/src/components/switch.rs');
      assert.equal(sources[rust['Generated values']].path, 'crates/style/src/measured/shadcn_nova/switch.rs');
    }
    assert.ok(sources[ref.Example].path.endsWith('/field-' + id + '.tsx'));
    if (['demo','rtl'].includes(id)) {
      assert.match(sources[rust['Checkout form']].code, /checkout-exp-month/);
      assert.match(sources[rust.options].code, /Select/);
      assert.ok(sources[ref.select].path.endsWith('/select.tsx'));
    }
    if (id === 'slider') {
      assert.match(sources[rust['Range behavior']].code, /fn drag/);
      assert.match(sources[rust['Range input']].code, /ViewEvent::Drag/);
      assert.match(sources[ref.slider].code, /SliderPrimitive.Thumb/);
    }
  }
});

test('Empty uses production composition and only the reference frame supplies preview geometry', () => {
  const {sources, examples} = collectSources();
  const sample = readFileSync(new URL('./src/viewer_empty.rs', import.meta.url), 'utf8');
  assert.doesNotMatch(sample, /\.(?:class|recipe|nova|rhea|set_presentation)\(|mikui_style::|set_property\(/);
  for (const {id} of readJson('./viewer-empty-rows.json')) {
    const {rust,ref} = examples['empty/' + id];
    assert.match(sources[rust['Empty API and parts']].code, /impl LowerToTree for Empty/);
    assert.ok(sources[ref.Example].path.endsWith('/empty-' + id + '.tsx'));
    if (id === 'input-group') {
      assert.match(sources[rust['Input Group']].code, /addon_kbd/);
      assert.match(sources[ref.Kbd].code, /function Kbd/);
    }
  }
});

test('Input and Input Group expose the editors, recipes and behavior behind every sample', () => {
  const {sources,examples} = collectSources();
  for (const component of ['input','input-group']) {
    const path = './src/viewer_' + component.replaceAll('-', '_') + '.rs';
    // The page gives one textarea `font-mono text-sm` itself. Nothing else is styled here.
    const sample = readFileSync(new URL(path, import.meta.url), 'utf8')
      .replaceAll('.class("font-mono text-sm")', '');
    assert.doesNotMatch(sample, /\.(?:class|recipe|nova|rhea|set_presentation)\(|mikui_style::|set_property\(/);
    for (const {id} of readJson('./viewer-' + component + '-rows.json')) {
      const {rust,ref} = examples[component + '/' + id];
      assert.ok(sources[ref.Example].path.endsWith('/' + component + '-' + id + '.tsx'));
      assert.ok(sources[rust.Example].path.endsWith(path.slice(1)));
      assert.ok(rust['Text field API'] && rust['WebGPU editor'] && rust['DOM editor']);
      if (component === 'input-group' || id === 'input-group') {
        assert.ok(rust['Group recipe'] && rust['Input Group'] && rust['Graphics group'] && ref.Group);
      }
    }
  }
  const {rust,ref} = examples['input-group/button'];
  assert.match(sources[rust['Headless feedback']].code, /confirm_copy/);
  assert.match(sources[ref.Clipboard].code, /writeText/);
  assert.match(sources[examples['input/file'].rust['Canvas file picker']].code,/HtmlInputElement/);
  assert.match(sources[examples['input/form'].rust['Implicit submission']].code,/form::implicit/);
});

test('Input OTP sources expose joined slots, editing and example composition', () => {
  const {sources, examples} = collectSources();
  // The page's `Field` has `gap-2`, which `FieldGroup` has no method for. Nothing else is styled here.
  const sample = readFileSync(new URL('./src/viewer_input_otp.rs', import.meta.url), 'utf8')
    .replaceAll('.class("gap-2")', '');
  assert.doesNotMatch(sample, /\.(?:class|recipe|nova|rhea|set_presentation)\(|mikui_style::|set_property\(/);
  const rows = readJson('./viewer-input-otp-rows.json');
  assert.equal(rows.length, 10);
  for (const {id} of rows) {
    const {rust, ref} = examples['input-otp/' + id];
    assert.ok(sources[ref.Example].path.endsWith('/input-otp-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/input-otp.tsx'));
    assert.match(sources[rust.otp].code, /\.display_slots\(\)/);
    assert.ok(!rust.pattern && !rust.separator, id + ' excludes unrelated examples with the same names as builder methods');
    assert.match(sources[rust['Slot composition and updates']].code, /input-otp-slot/);
    assert.match(sources[rust['Headless editor']].code, /pub enum InputOtpPattern/);
    assert.match(sources[rust['Single-line paste']].code, /fn strip_line_breaks/);
    for (const section of ['WebGPU keyboard', 'WebGPU paste']) {
      assert.match(sources[rust[section]].code, /EditorProjection::edit/);
    }
    assert.ok(rust.Recipe && rust['DOM editor'] && rust['WebGPU editor']);
  }
});

test('Item source exposes the real recipes, retained links, assets and dropdown menu', () => {
  const {sources, examples} = collectSources();
  const sample = readFileSync(new URL('./src/viewer_item.rs', import.meta.url), 'utf8');
  assert.doesNotMatch(sample, /\.(?:class|recipe|nova|rhea|set_presentation|on_press)\(|mikui_style::|set_property\(/);
  const rows = readJson('./viewer-item-rows.json');
  assert.equal(rows.length, 11);
  for (const {id} of rows) {
    const {rust, ref} = examples['item/' + id];
    assert.ok(sources[ref.Example].path.endsWith('/item-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/item.tsx'));
    assert.ok(sources[rust['Item recipe']].path.endsWith('/style/src/item.rs'));
    assert.match(sources[rust['DOM fallback styles']].code, /mikui-item-content/);
    assert.match(sources[rust['DOM line limit']].code, /LineClamp/);
    assert.match(sources[rust['Canvas text measurement']].code, /LineClamp/);
    if (['demo', 'image', 'link', 'rtl'].includes(id)) {
      assert.match(sources[rust['Retained link']].code, /Link/);
      assert.match(sources[rust['Canvas navigation']].code, /control_link/);
    }
  }
  const avatar = examples['item/avatar'].rust;
  assert.match(sources[avatar['Avatar group recipe']].code, /expand_at/);
  const header = examples['item/header'].rust;
  assert.equal((sources[header['Model photos']].code.match(/\.webp"/g) ?? []).length, 3);
  const dropdown = examples['item/dropdown'].rust;
  assert.match(sources[dropdown.Example].code, /MenuEntry::new\(name\)\.content\(/);
  assert.match(sources[dropdown['Dropdown Menu']].code, /pub fn content\(/);
});

test('Message shows shared parts, recipes and pinned code for every thread', () => {
  const {sources, examples} = collectSources();
  const sample = readFileSync(new URL('./src/viewer_message.rs', import.meta.url), 'utf8');
  assert.doesNotMatch(sample, /mikui_style::|set_presentation|set_property|\.(?:nova|rhea|recipe|class|content_class|icon_class)\(/);
  for (const {id} of readJson('./viewer-message-rows.json')) {
    const {rust, ref} = examples['message/' + id];
    assert.ok(sources[ref.Example].path.endsWith('/message-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/rhea/message.tsx'));
    assert.match(sources[rust.Example].code, /MessageThread::new/);
    assert.match(sources[rust['Message parts']].code, /fn lower_avatar/);
    assert.match(sources[rust['Thread recipe']].code, /fn message_group/);
    assert.match(sources[rust['Content recipes']].code, /fn bubble/);
  }
  assert.match(sources[examples['message/actions'].rust.action].code, /\.title\(label\)/);
  assert.match(sources[examples['message/attachment'].rust.Example].code, /Attachment::preview/);
});

test('Marker exposes the shared builder, recipe, effects and pinned reference for each row', () => {
  const {sources, examples} = collectSources();
  const sample = readFileSync(new URL('./src/viewer_marker.rs', import.meta.url), 'utf8');
  assert.doesNotMatch(sample, /mikui_style::|set_presentation|set_property|\.(?:nova|rhea|recipe|class|content_class|icon_class)\(/);
  for (const {id} of readJson('./viewer-marker-rows.json')) {
    const {rust, ref} = examples['marker/' + id];
    assert.ok(sources[ref.Example].path.endsWith('/marker-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/rhea/marker.tsx'));
    assert.match(sources[rust.Example].code, /MarkerGroup::new/);
    assert.match(sources[rust.marker].code, /Marker::new/);
    assert.match(sources[rust['Marker parts']].code, /fn lower_parts/);
    assert.match(sources[rust['Marker recipe']].code, /fn marker_group/);
  }
  assert.match(sources[examples['marker/link-button'].rust.Revert].code, /notify/);
  assert.match(sources[examples['marker/shimmer'].ref.Shimmer].code, /@utility shimmer/);
  assert.match(sources[examples['marker/shimmer'].rust['WebGPU shimmer']].code, /Shimmer::DURATION_SECONDS/);
});

test('Kbd and Label display the compiled compositions and their actual reference sources', () => {
  const {sources, examples} = collectSources();
  for (const component of ['kbd', 'label']) {
    const sample = readFileSync(new URL('./src/viewer_' + component + '.rs', import.meta.url), 'utf8');
    assert.doesNotMatch(sample, /mikui_style::|set_presentation|set_property|\.(?:nova|rhea|recipe|class)\(/);
    for (const {id} of readJson('./viewer-' + component + '-rows.json')) {
      const {rust, ref} = examples[component + '/' + id];
      const alias = id === 'field' ? 'field-demo' : component + '-' + id;
      assert.ok(sources[ref.Example].path.endsWith('/' + alias + '.tsx'));
      assert.ok(sources[rust.Example].path.endsWith('/viewer_' + (id === 'field' ? 'field' : component) + '.rs'));
      if (component === 'kbd') {
        assert.match(sources[rust['Keyboard parts']].code, /fn lower_cap/);
        assert.match(sources[rust['Keycap recipe']].code, /pub fn kbd/);
      } else if (id !== 'field') {
        assert.match(sources[rust.Label].code, /fn associated_control/);
        assert.match(sources[rust.terms].code, /for_id/);
      }
    }
  }
  assert.match(sources[examples['kbd/tooltip'].rust['Shortcut tooltip']].code, /bind_hover_anchor/);
  assert.match(sources[examples['kbd/tooltip'].ref.Tooltip].code, /TooltipPrimitive/);
  assert.match(sources[examples['kbd/input-group'].rust.search_icon].code, /glyph::SEARCH/);
  assert.match(sources[examples['label/field'].rust['Checkout form']].code, /FieldGroup/);
});

test('Resizable shows the shared model, DOM host and missing canvas host', () => {
  const rows = readJson('./viewer-resizable-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'vertical', 'handle', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['resizable/' + id];
    assert.equal(sources[rust['Headless behavior']].path, 'crates/core/src/headless/resizable.rs');
    assert.equal(sources[rust['DOM host']].path, 'crates/web/src/resizable.rs');
    assert.match(sources[rust['DOM mount']].code, /WebResizable::new/);
    assert.match(sources[rust['Split configuration']].code, /fn split_config/);
    assert.match(sources[rust['Authored class value']].code, /fn authored/);
    assert.match(sources[rust['Missing WebGPU host']].code, /no Resizable mount/);
    assert.ok(sources[ref.Example].path.endsWith('/examples/resizable-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith(id === 'rtl' ? '/ui/resizable-rtl.tsx' : '/ui/resizable.tsx'));
  }
});

test('Scroll Area shows the public parts and pinned examples', () => {
  const rows = readJson('./viewer-scroll-area-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'horizontal-demo', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['scroll-area/' + id];
    assert.equal(sources[rust['Scroll Area API']].path, 'crates/core/src/components/scroll_area.rs');
    assert.equal(sources[rust['DOM renderer']].path, 'crates/web/src/render/scroll_area.rs');
    for (const part of [/"scroll-area-viewport"/, /"scroll-area-scrollbar"/, /"scroll-area-thumb"/]) {
      assert.match(sources[rust['DOM renderer']].code, part);
    }
    assert.match(sources[rust['WebGPU renderer']].code, /fn render_scroll_area/);
    assert.ok(sources[ref.Example].path.endsWith('/examples/scroll-area-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith(id === 'rtl' ? '/ui/scroll-area-rtl.tsx' : '/ui/scroll-area.tsx'));
  }
});

test('Select shows the public API, headless selection and pinned examples', () => {
  const rows = readJson('./viewer-select-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'align-item', 'groups', 'scrollable', 'disabled', 'invalid', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['select/' + id];
    assert.equal(sources[rust['Select API and parts']].path, 'crates/core/src/components/select.rs');
    assert.equal(sources[rust['Headless selection']].path, 'crates/core/src/headless/select.rs');
    // The list is the component's own, so both renderers' hosts are shown, with
    // the values generated for it.
    assert.equal(sources[rust['Select list']].path, 'crates/core/src/components/select/list.rs');
    assert.match(sources[rust['List placement']].code, /pub fn place_list/);
    for (const [tab, part] of [['Generated trigger values', 'trigger'], ['Generated list values', 'list'], ['Generated motion values', 'motion']]) {
      assert.equal(sources[rust[tab]].path, `crates/style/src/measured/shadcn_nova/select_${part}.rs`);
    }
    for (const part of ['trigger', 'list', 'motion']) {
      assert.match(sources[rust[`DOM ${part} rules`]].code, new RegExp(`generated: select-${part}, start[\\s\\S]*end \\*/$`));
    }
    assert.equal(sources[rust['DOM list']].path, 'crates/web/src/render/select_list.rs');
    assert.equal(sources[rust['WebGPU painting']].path, 'crates/graphics/src/walker/select_list.rs');
    assert.equal(sources[rust['Canvas list input']].path, 'crates/web/src/canvas/select_list.rs');
    assert.equal(rust['Select recipe'], undefined, 'the native recipe is not the Select shown');
    assert.ok(sources[ref.Example].path.endsWith('/examples/select-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/select.tsx'));
  }
  assert.match(sources[examples['select/demo'].rust.options].code, /SelectOption::new/);
  assert.match(sources[examples['select/align-item'].rust['Align Item switch']].code, /set_select_align_item/);
});

test('Table shows the public element and pinned examples', () => {
  const rows = readJson('./viewer-table-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'footer', 'actions', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['table/' + id];
    assert.ok(sources[rust.Example].path.endsWith('/src/viewer_table/' + id + '.rs'));
    assert.equal(sources[rust['Table API']].path, 'crates/core/src/components/table.rs');
    assert.match(sources[rust['DOM renderer']].code, /NodeKind::Table\(_\)[\s\S]*NodeKind::TableCell/);
    assert.match(sources[rust['WebGPU renderer']].code, /fn render_table_row/);
    assert.ok(sources[ref.Example].path.endsWith('/examples/table-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith(id === 'rtl' ? '/ui/table-rtl.tsx' : '/ui/table.tsx'));
  }
});

test('Separator shows the public element and pinned examples', () => {
  const rows = readJson('./viewer-separator-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'vertical', 'menu', 'list', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['separator/' + id];
    assert.equal(sources[rust['Separator API']].path, 'crates/core/src/components/separator.rs');
    assert.match(sources[rust['DOM renderer']].code, /fn render_separator/);
    assert.match(sources[rust['WebGPU renderer']].code, /impl WgpuRenderable for SeparatorRenderer[\s\S]*ctx\.scene\.quad/);
    assert.ok(sources[ref.Example].path.endsWith('/examples/separator-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/separator.tsx'));
  }
});

test('Sheet shows the shared model, DOM host and missing canvas host', () => {
  const rows = readJson('./viewer-sheet-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'side', 'no-close-button', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['sheet/' + id];
    assert.equal(sources[rust['Headless behavior']].path, 'crates/core/src/headless/sheet.rs');
    assert.match(sources[rust['DOM mount']].code, /WebSheet::new/);
    assert.match(sources[rust['Panel configuration']].code, /fn panel_config/);
    // Panels use production sizing and authored layout only.
    assert.doesNotMatch(sources[rust['DOM mount']].code, /extent|inner_width|inner_height/);
    assert.match(sources[rust['Missing WebGPU host']].code, /no Sheet mount/);
    assert.ok(sources[ref.Example].path.endsWith('/examples/sheet-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith(id === 'rtl' ? '/ui/sheet-rtl.tsx' : '/ui/sheet.tsx'));
  }
});

test('Sidebar shows the shared model, DOM host, icons and missing canvas host', () => {
  assert.deepEqual(readJson('./viewer-sidebar-rows.json').map(({id}) => id), ['demo']);
  const {sources, examples} = collectSources();
  const {rust, ref} = examples['sidebar/demo'];
  assert.equal(sources[rust['Headless behavior']].path, 'crates/core/src/headless/sidebar.rs');
  assert.match(sources[rust['DOM mount']].code, /WebSidebar::new/);
  assert.match(sources[rust.Icons].code, /PANEL_LEFT/);
  assert.match(sources[rust['Team selection']].code, /set_button_state/);
  assert.match(sources[rust['Menu callback']].code, /on_select/);
  assert.match(sources[rust.Navigation].code, /team_switcher/);
  // No recipe styling is authored into the scene.
  assert.doesNotMatch(sources[rust.Navigation].code, /text-muted|pl-5/);
  assert.match(sources[rust['Missing WebGPU host']].code, /no Sidebar mount/);
  assert.ok(sources[ref.Example].path.endsWith('/examples/sidebar-demo.tsx'));
  assert.ok(sources[ref.Component].path.endsWith('/ui/sidebar.tsx'));
});

test('Skeleton shows the shared component and both hosts', () => {
  const rows = readJson('./viewer-skeleton-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'avatar', 'card', 'text', 'form', 'table', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['skeleton/' + id];
    assert.equal(sources[rust.Component].path, 'crates/core/src/components/skeleton.rs');
    assert.match(sources[rust['DOM host']].code, /fn render_skeleton/);
    assert.match(sources[rust['WebGPU host']].code, /fn skeleton/);
    assert.match(sources[rust['WebGPU renderer']].code, /impl WgpuRenderable for SkeletonRenderer/);
    assert.match(sources[rust['Generated values']].code, /ROOT_OPACITY: Animation/);
    assert.match(sources[rust['DOM rules']].code, /@keyframes mikui-skeleton/);
    assert.match(sources[rust['WebGPU pulse']].code, /ROOT_OPACITY/);
    assert.match(sources[rust['WebGPU animation']].code, /setTime\(/);
    assert.match(sources[rust['WebGPU clock']].code, /fn set_animation_time/);
    assert.ok(sources[ref.Example].path.endsWith('/examples/skeleton-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/skeleton.tsx'));
  }
});

test('Slider shows the shared model and hosts', () => {
  const rows = readJson('./viewer-slider-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'range', 'multiple', 'vertical', 'controlled', 'disabled', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['slider/' + id];
    for (const [tab, path, code] of [
      ['Component', 'crates/core/src/components/slider.rs', /pub struct Slider\b/],
      ['Core parts', 'crates/core/src/components/slider/parts.rs', /pub\(crate\) fn mount\(/],
      ['Headless values', 'crates/core/src/headless/slider_values.rs', /pub struct SliderValues\b/],
      ['DOM host', 'crates/web/src/render/slider.rs', /fn add_input\(/],
      ['WebGPU host', 'crates/web/src/canvas/sliders.rs', /fn sync_native_sliders\(/],
    ]) {
      assert.equal(sources[rust[tab]].path, path);
      assert.match(sources[rust[tab]].code, code);
    }
    assert.match(sources[rust['DOM input']].code, /fn wire\(/);
    assert.match(sources[rust['WebGPU input']].code, /fn dispatch_view_control/);
    // Only the Controlled example has a readout, from the labelled range.
    if (id === 'controlled') assert.match(sources[rust['Labelled range']].code, /impl LowerToTree for RangeSlider/);
    else assert.equal(rust['Labelled range'], undefined);
    assert.ok(sources[ref.Example].path.endsWith('/examples/slider-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith('/ui/slider.tsx'));
  }
});

test('Switch shows the shared component, its generated values, Field labelling and both hosts', () => {
  const rows = readJson('./viewer-switch-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'description', 'choice-card', 'disabled', 'invalid', 'sizes', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['switch/' + id];
    assert.equal(sources[rust.Component].path, 'crates/core/src/components/switch.rs');
    assert.match(sources[rust.Component].code, /pub struct Switch\b/);
    assert.match(sources[rust.Activation].code, /^pub fn activate/);
    assert.equal(sources[rust['Generated values']].path, 'crates/style/src/measured/shadcn_nova/switch.rs');
    assert.match(sources[rust['DOM rules']].code, /input\.switch\[role=switch\]/);
    assert.match(sources[rust['DOM host']].code, /fn render_toggle/);
    assert.match(sources[rust['WebGPU host']].code, /pub fn toggle_state/);
    assert.equal('Card rules' in rust, id === 'choice-card');
    assert.match(sources[rust['Field labelling']].code, /pub fn invalid/);
    assert.ok(sources[ref.Example].path.endsWith('/examples/switch-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith(id === 'rtl' ? '/ui/switch-rtl.tsx' : '/ui/switch.tsx'));
  }
});

test('Tabs shows the shared component, its parts, both hosts and the stylesheet', () => {
  const rows = readJson('./viewer-tabs-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'line', 'vertical', 'disabled', 'icons', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['tabs/' + id];
    assert.equal(sources[rust.Component].path, 'crates/core/src/components/tabs.rs');
    assert.match(sources[rust.Component].code, /pub struct Tabs\b/);
    assert.equal(sources[rust['Core parts']].path, 'crates/core/src/components/tabs/parts.rs');
    assert.equal(sources[rust['DOM host']].path, 'crates/web/src/render/tabs.rs');
    assert.match(sources[rust['DOM rules']].code, /generated: tabs-trigger, start/);
    assert.equal(sources[rust['WebGPU host']].path, 'crates/graphics/src/walker/tabs.rs');
    assert.equal('Card' in rust, id === 'demo' || id === 'rtl');
    assert.equal(sources[rust.Example].path, `examples/shadcn-parity/src/viewer_tabs/${id}.rs`);
    assert.ok(sources[ref.Example].path.endsWith('/examples/tabs-' + id + '.tsx'));
    assert.ok(sources[ref.Component].path.endsWith(id === 'rtl' ? '/viewer-reference/tabs-rtl.tsx' : '/ui/tabs.tsx'));
  }
});

test('Spinner shows the shared component and both hosts', () => {
  const rows = readJson('./viewer-spinner-rows.json');
  assert.deepEqual(rows.map(({id}) => id), ['demo', 'custom', 'size', 'button', 'badge', 'input-group', 'empty', 'rtl']);
  const {sources, examples} = collectSources();
  for (const {id} of rows) {
    const {rust, ref} = examples['spinner/' + id];
    const adorned = id === 'button' || id === 'badge';
    assert.equal(sources[rust.Component].path, `crates/core/src/components/${adorned ? id : 'spinner'}.rs`);
    assert.match(sources[rust['DOM host']].code, adorned ? /^fn add_button_adornment\(/ : /^fn render_spinner\(/);
    assert.match(sources[rust['DOM host']].code, /spinner_element\(/);
    assert.match(sources[rust['DOM spinner']].code, /^fn spinner_element\([\s\S]*"mikui-spinner /);
    if (id === 'badge') assert.match(sources[rust['DOM Badge']].code, /^fn render_badge\([\s\S]*add_button_adornment\(/);
    const renderer = sources[rust['WebGPU renderer']];
    if (id === 'button') {
      assert.match(sources[rust.Component].code, /pub struct Button\b[\s\S]*pub fn loading\(/);
      assert.equal(renderer.path, 'crates/graphics/src/walker.rs');
      assert.match(renderer.code, /^fn render_button\([\s\S]*spinner::paint\(ctx, icon_rect/);
    } else if (id === 'badge') {
      assert.match(sources[rust.Component].code, /pub struct Badge\b[\s\S]*pub fn spinner\(/);
      assert.equal(renderer.path, 'crates/graphics/src/bridge.rs');
      assert.match(renderer.code, /impl WgpuRenderable for BadgeRenderer[\s\S]*badge_nova as badge/);
      assert.match(sources[rust['WebGPU Badge paint']].code, /^pub\(crate\) fn paint\([\s\S]*spinner::paint\(ctx, bounds/);
    } else {
      assert.match(sources[rust.Component].code, /pub struct Spinner\b/);
      assert.match(renderer.code, /impl WgpuRenderable for SpinnerRenderer[\s\S]*fn arc\(/);
    }
    if (adorned) {
      assert.match(sources[rust['WebGPU spinner paint']].code, /^pub\(crate\) fn paint\([\s\S]*fn arc\(/);
      assert.doesNotMatch(renderer.code, /struct SpinnerRenderer/);
    }
    assert.match(sources[rust['WebGPU animation']].code, /setTime\(/);
    assert.match(sources[rust['WebGPU clock']].code, /fn set_animation_time/);
    assert.ok(sources[ref.Example].path.endsWith('/examples/spinner-' + id + '.tsx'));
    // Customization defines its own glyph instead of the registry component.
    if (id === 'custom') assert.match(sources[ref.Component].code, /function Spinner[\s\S]*LoaderIcon/);
    else assert.ok(sources[ref.Component].path.endsWith('/ui/spinner.tsx'));
  }
});

test('RTL rows show the localization helper they call', () => {
  const {sources, examples} = collectSources();
  const called = {select: 'localized_with_query', switch: 'localized_with_query',
    'radio-group': 'localized_with_query', sheet: 'localized', spinner: 'localized'};
  for (const [page, helper] of Object.entries(called)) {
    const {rust} = examples[page + '/rtl'];
    assert.match(sources[rust.Example].code, new RegExp('\\b' + helper + '\\('), page);
    assert.match(sources[rust['Language direction']].code, new RegExp('^pub\\(super\\) fn ' + helper + '<'), page);
  }
});

const preview = name => `<ComponentPreview styleName="base-nova" name="${name}" />`;
const upstream = (body, description = 'Displays a thing.') => `---\ntitle: Thing\ndescription: ${description}\n---\n\n${body}\n`;
const textsOf = body => extractPage('thing', upstream(body)).examples.map(({ text }) => text);
const textOf = body => textsOf(body)[0];

test('an example takes the text between its heading, or the previous preview, and itself', () => {
  assert.equal(extractPage('thing', upstream(preview('a'), '"Quoted: text."')).description, 'Quoted: text.');
  assert.deepEqual(textsOf(`${preview('a')}\n\n## Usage\n\nNot shown.\n\n## Size\n\nSoft\nwrapped.\n\nSecond.\n\n${preview('b')}`),
    [null, 'Soft wrapped.\n\nSecond.']);
  // Any heading level; a heading inside code is code.
  assert.deepEqual(textsOf(`## Parent\n\nIntroduction.\n\n#### Child\n\nOnly this.\n\n\`\`\`md\n## Not a heading\n\`\`\`\n\n${preview('a')}\n\nBetween the two.\n\n${preview('a')}\n${preview('c')}`),
    ['Only this.', 'Between the two.', null]);
  // A preview tag over several lines, with `>` inside an attribute.
  assert.equal(textOf('Before.\n\n<ComponentPreview\n  name="a"\n  className="[&>div]:w-full"\n/>'), 'Before.');
});

test('code, imports, side notes, install steps and wrappers are left out of a text', () => {
  const body = `import { Icon } from "lucide-react"

## A

Kept.

\`\`\`tsx showLineNumbers
<Thing />

# not a heading
\`\`\`

<Callout variant="info" icon={<Icon className="x" />}>
  A side note.
</Callout>

<div className="wrap">

Also kept.

</div>

<Steps>

<Step>Install it.</Step>

${preview('a')}

<Callout>After the preview.</Callout>

</Steps>`;
  assert.equal(textOf(body), 'Kept.\n\nAlso kept.');
  assert.equal(textOf(`<Callout>\nOnly a note.\n</Callout>\n\n${preview('a')}`), null);
});

test('a paragraph that only introduced removed code is left out and reported', () => {
  const page = extractPage('thing', upstream(`Kept.\n\nAdd this to your\nstyles:\n\n\`\`\`css\na {}\n\`\`\`\n\n${preview('a')}`));
  assert.equal(page.examples[0].text, 'Kept.');
  assert.deepEqual(page.dropped, ['Add this to your styles:']);
  assert.equal(textOf(`Like this:\n\n${preview('a')}`), 'Like this:');
});

test('a figure caption is the text of the preview in that figure', () => {
  const body = `Above.\n\n<figure className="x">\n  ${preview('a')}\n  <figcaption className="y">\n    A sidebar that\n    collapses.\n  </figcaption>\n</figure>\n\nNext.\n\n${preview('b')}`;
  assert.deepEqual(textsOf(body), ['A sidebar that collapses.', 'Next.']);
});

test('lists, code words, bold and links are kept, and code words are not read as markup', () => {
  const text = 'Use `<Tag />`, `a[0]` and `*`: **bold `b`** or [a `[link]`](/docs/a).\n\n- one\n  continued\n- two\n\n1. first\n2. second';
  assert.equal(textOf(`${text}\n\n${preview('a')}`), text.replace('one\n  continued', 'one continued'));
});

test('unknown markup in a text fails and names the page and the example', () => {
  for (const markup of [
    '<Kbd>K</Kbd>', 'An <br/> break', '{value}', '| a | b |\n| - | - |', '> quoted', '![image](/a.png)', '*italic*', '_italic_',
    '- one\n  - nested', 'A [reference][1] link', 'Unclosed `code', 'AT&amp;T', 'Title\n---', '[mail](mailto:a@b.invalid)', '</Tabs>',
  ]) {
    assert.throws(() => textOf(`${markup}\n\n${preview('a-b')}`), /thing a-b/, markup);
  }
  assert.throws(() => extractPage('thing', upstream('No preview.')), /thing/);
  assert.throws(() => extractPage('thing', upstream(preview('a'), '')), /description of thing/);
  assert.throws(() => extractPage('thing', upstream('<ComponentPreview />')), /thing/);
});

test('texts are shown as plain data: code, bold, lists and links against their own page', () => {
  const page = 'https://ui.shadcn.com/docs/components/base/calendar';
  assert.deepEqual(parseText('A `<b>` and **so `x`** [the guide](#hijri).\n\n- one\n- [two](/docs/rtl)'), [
    { type: 'p', children: [
      { type: 'text', value: 'A ' }, { type: 'code', value: '<b>' }, { type: 'text', value: ' and ' },
      { type: 'strong', children: [{ type: 'text', value: 'so ' }, { type: 'code', value: 'x' }] },
      { type: 'text', value: ' ' }, { type: 'link', href: '#hijri', children: [{ type: 'text', value: 'the guide' }] },
      { type: 'text', value: '.' },
    ] },
    { type: 'ul', items: [[{ type: 'text', value: 'one' }], [{ type: 'link', href: '/docs/rtl', children: [{ type: 'text', value: 'two' }] }]] },
  ]);
  assert.equal(linkUrl('#hijri', page), page + '#hijri');
  assert.equal(linkUrl('/docs/rtl', page), 'https://ui.shadcn.com/docs/rtl');
  assert.equal(linkUrl('button', page), 'https://ui.shadcn.com/docs/components/base/button');
  assert.equal(linkUrl('http://example.invalid/', page), 'http://example.invalid/');
  for (const href of ['javascript:alert(1)', 'data:text/html,x', 'mailto:a@b.invalid']) assert.equal(linkUrl(href, page), null);
  assert.doesNotMatch(readFileSync(new URL('./viewer-texts.mjs', import.meta.url), 'utf8'), /innerHTML|insertAdjacentHTML|outerHTML/);
});

const stored = readJson('./viewer-texts.json');

test('the stored texts belong to the pinned pages and have not been changed by hand', () => {
  assert.equal(stored.digest, digest(stored));
  const changed = structuredClone(stored);
  changed.components.button.examples[1].text = changed.components.button.examples[1].text.replace('change', 'alter');
  assert.notEqual(digest(changed), stored.digest);
  const { revision, pages } = readJson('./viewer-examples.json');
  assert.equal(stored.revision, revision);
  assert.ok(readFileSync(new URL('./viewer-reference/README.md', import.meta.url), 'utf8').includes(`revision \`${revision}\``));
  assert.deepEqual(Object.keys(stored.components), Object.keys(pages));
  for (const [id, { description, examples }] of Object.entries(stored.components)) {
    assert.ok(description, id);
    assert.deepEqual(examples.map(({ name }) => name), pages[id], id);
    assert.ok(examples.every(({ text }) => text === null || text.trim()), id);
  }
  assert.ok(stored.source.url.includes(revision) && stored.source.directory);
  assert.equal(stored.license.name, 'MIT');
  assert.ok(readFileSync(new URL(stored.license.file, import.meta.url), 'utf8').includes(stored.license.copyright));
});

test('the coverage report matches the stored texts', () => {
  const report = readFileSync(new URL('./VIEWER-TEXTS.md', import.meta.url), 'utf8');
  assert.equal(report, textsReport(stored));
  const examples = Object.values(stored.components).flatMap(page => page.examples);
  const without = examples.filter(({ text }) => !text).length;
  assert.ok(report.includes(`| Examples | ${examples.length - without} | ${without} | ${examples.length} |`));
  assert.ok(report.includes(`| Component descriptions | ${ids.length} | 0 | ${ids.length} |`));
  assert.ok(report.includes('- button (8): `button-demo`, `button-default`'));
});

test('every example row finds the text of its own page', () => {
  const viewer = collectSources();
  for (const component of documented) {
    const rows = readJson(`./viewer-${component}-rows.json`);
    const texts = rowTexts(component, rows, viewer, stored);
    // The rows follow the page's order, without the pending examples.
    const pending = (pendingExamples[component] ?? []).map(({ id }) => component + '-' + id);
    assert.deepEqual(texts, stored.components[component].examples.filter(({ name }) => !pending.includes(name)).map(({ text }) => text), component);
  }
  const entry = (component, name) => stored.components[component].examples.find(example => example.name === name).text;
  for (const [component, name, elsewhere] of [['direction', 'card-rtl', 'card'], ['label', 'field-demo', 'field']]) {
    const rows = readJson(`./viewer-${component}-rows.json`);
    const texts = rowTexts(component, rows, viewer, stored);
    const index = rows.findIndex(({ id }) => viewer.sources[viewer.examples[component + '/' + id].ref.Example].path.endsWith(`/${name}.tsx`));
    assert.ok(index >= 0 && entry(component, name), component);
    assert.equal(texts[index], entry(component, name));
    assert.notEqual(texts[index], entry(elsewhere, name));
  }
});

test('a new example gets its text from the same command, without a hand-written entry', () => {
  const page = upstream(`## Demo\n\n${preview('thing-demo')}\n\n## Fresh\n\nThe \`fresh\` one.\n\n${preview('thing-fresh')}\n\nAgain.\n\n${preview('thing-fresh')}`);
  const { description, examples } = extractPage('thing', page);
  const texts = textsFile({ thing: { description, examples } });
  const rows = [{ id: 'demo' }, { id: 'new' }, { id: 'new-again' }];
  const reference = name => ({ ref: { Example: name } });
  const viewer = {
    examples: { 'thing/demo': reference('a'), 'thing/new': reference('b'), 'thing/new-again': reference('b') },
    sources: { a: { path: 'x/thing-demo.tsx' }, b: { path: 'x/thing-fresh.tsx' } },
  };
  assert.deepEqual(rowTexts('thing', rows, viewer, texts), [null, 'The `fresh` one.', 'Again.']);
  viewer.sources.b.path = 'x/thing-missing.tsx';
  assert.throws(() => rowTexts('thing', rows, viewer, texts), /thing\/new \(thing-missing\)/);
});
