// Bundle only source excerpts used by the interactive comparison. Read the
// inputs to this build, including local edits, rather than files from HEAD.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { documented } from './viewer.mjs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = new URL('./', import.meta.url);
const fixture = 'examples/shadcn-parity/';
const shared = 'examples/showcase-common/src/';
const button = fixture + 'src/viewer_button.rs';
const rtl = fixture + 'src/viewer_rtl.rs';
const reference = fixture + 'viewer-reference/';

export function collectSources() {
  const sources = {};
  const files = new Map();
  function read(file) {
    if (!files.has(file)) files.set(file, readFileSync(new URL('../../' + file, here), 'utf8'));
    return files.get(file);
  }

  // Rustfmt keeps the closing brace of a top-level function in column one.
  // Match whole lines and fail the build if a requested excerpt disappears.
  function excerpt(path, from = /^/, through, offset = 0, after = /^/) {
    const lines = read(path).trimEnd().split('\n');
    const scope = lines.findIndex(line => after.test(line));
    const start = typeof from === 'number' ? from - 1 : lines.findIndex((line, i) => scope >= 0 && i >= scope && from.test(line));
    const end = through ? lines.findIndex((line, i) => i >= start && through.test(line)) + offset : lines.length - 1;
    if (start < 0 || start >= lines.length || end < start) throw Error(`Missing source in ${path} for ${from} … ${through}`);
    const key = `${path}:${start + 1}-${end + 1}`;
    sources[key] = { path, line: start + 1, code: lines.slice(start, end + 1).join('\n') };
    return key;
  }
  const fn = (file, name) => excerpt(file, new RegExp(`^(?:pub[^ ]* )?fn ${name}(?:<[^>]*>)?\\(`), /^}$/);
  const tsx = name => excerpt(reference + name + '.tsx');
  const layout = {
    'DOM layout utilities': excerpt(fixture + 'viewer-layout.css'),
    'Shared theme and fonts': excerpt(fixture + 'tokens.css'),
    'WebGPU theme': fn(fixture + 'src/lib.rs', 'canvas_theme'),
  };
  const recipe = {
    'Shared recipe colors': excerpt('crates/style/src/recipe.rs'),
    'DOM color resolution': excerpt('crates/web/src/render/recipe.rs'),
    'WebGPU color resolution': fn('crates/graphics/src/theme.rs', 'recipe_color'),
  };
  const buttonParts = {
    ...recipe,
    'Row layout': fn(button, 'row'),
    'Button API': excerpt('crates/core/src/components/button.rs', /^use /, /^impl Component for Button/),
    'Sizing rules': excerpt('crates/runtime/src/props.rs', /^impl ButtonDetails /, /^}/),
    'Size metrics': excerpt('crates/style/src/button.rs'),
    'Element options': excerpt('crates/runtime/src/props.rs', /^impl ButtonSize /, /^}/),
    'DOM renderer': fn('crates/web/src/render.rs', 'render_button'),
    'DOM content': fn('crates/web/src/render.rs', 'paint_button_content'),
    'DOM styles': excerpt('crates/web/styles.css', /^  :where\(\.btn\[data-size\]\) \{/, /^}/, -1),
    'WebGPU renderer': fn('crates/graphics/src/walker.rs', 'render_button'),
    'WebGPU colors': fn('crates/graphics/src/walker.rs', 'button_colors'),
  };
  // The real Select, with its list and the values generated for it.
  const code = path => /^#\[cfg\(test\)\]/m.test(read(path))
    ? excerpt(path, /^/, /^#\[cfg\(test\)\]/, -1) : excerpt(path);
  const select = () => ({
    'Select API and parts': code('crates/core/src/components/select.rs'),
    'Select list': code('crates/core/src/components/select/list.rs'),
    'List placement': code('crates/core/src/components/select/position.rs'),
    'Headless selection': code('crates/core/src/headless/select.rs'),
    'Generated trigger values': code('crates/style/src/measured/shadcn_nova/select_trigger.rs'),
    'Generated list values': code('crates/style/src/measured/shadcn_nova/select_list.rs'),
    'Generated motion values': code('crates/style/src/measured/shadcn_nova/select_motion.rs'),
    'DOM renderer': fn('crates/web/src/render.rs', 'render_select'),
    'DOM list': code('crates/web/src/render/select_list.rs'),
    'DOM trigger rules': excerpt('crates/web/styles.css', /^\/\* generated: select-trigger, start/, /^\/\* generated: select-trigger, end/),
    'DOM list rules': excerpt('crates/web/styles.css', /^\/\* generated: select-list, start/, /^\/\* generated: select-list, end/),
    'DOM motion rules': excerpt('crates/web/styles.css', /^\/\* generated: select-motion, start/, /^\/\* generated: select-motion, end/),
    'WebGPU list host': code('crates/graphics/src/select_host.rs'),
    'WebGPU painting': code('crates/graphics/src/walker/select_list.rs'),
    'Canvas list input': code('crates/web/src/canvas/select_list.rs'),
  });
  const examples = {};
  const rows = JSON.parse(read(fixture + 'viewer-button-rows.json'));
  const calls = [...read(button).matchAll(/^        \.child\(row\(\s*"([^"]+)"/gm)];
  if (calls.map(m => m[1]).join() !== rows.map(row => row.id).join()) {
    throw Error('Button source does not match the viewer rows');
  }
  for (const [index, { id }] of rows.entries()) {
    const name = ({ 'as-link': 'render', 'button-group': 'group-demo' })[id] ?? id;
    const rust = {};
    const line = read(button).slice(0, calls[index].index).split('\n').length;
    const call = excerpt(button, line, /^        (?:\.child\(row\(.*)?\)\)$/);
    rust['Example'] = call;
    if (id === 'size') rust['Sizes'] = fn(button, 'sizes');
    if (id === 'as-link') {
      rust['Login link'] = fn(button, 'styled_link');
      rust['WebGPU native link'] = excerpt('crates/web/src/canvas_links.rs');
    }
    if (id === 'button-group') {
      rust['Button groups'] = fn(button, 'grouped');
      rust['Menu items'] = fn(button, 'group_menu_model');
      rust['DOM menu'] = fn(button, 'mount_group_menu');
      rust['WebGPU trigger'] = fn(button, 'canvas_group_menu_trigger');
      rust['WebGPU menu'] = fn(button, 'canvas_group_menu');
      rust['DOM menu styles'] = excerpt('crates/web/styles.css', /^  :where\(\[data-slot="dropdown"\]/, /^}/, -1);
      rust['DOM group styles'] = excerpt('crates/web/styles.css', /^  :where\(\[data-slot="button-group"\]/, /^\/\* Keep the compact action/, -2);
      rust['WebGPU menu renderer'] = fn('crates/graphics/src/components/dropdown_panel.rs', 'dropdown_panel');
    }
    if (id === 'rtl') {
      rust['Language example'] = fn(rtl, 'examples');
      rust['Language selection'] = fn(rtl, 'rtl');
      rust['Languages'] = excerpt(rtl, /^const ARROW_RIGHT/, /^\];/);
      rust['WebGPU fonts'] = fn(rtl, 'configure_bidi_labels');
      rust['Language changes'] = fn(rtl, 'select_language');
    }
    const code = Object.values(rust).map(key => sources[key].code).join('\n');
    if (code.includes('icon_button(')) rust['Icon button'] = fn(button, 'icon_button');
    if (id !== 'as-link') rust['Button helper'] = fn(button, 'button');
    if (code.includes('icon_button(') || code.includes('with_icon(')) {
      rust['Icon helper'] = fn(button, 'with_icon');
      rust['SVG wrapper'] = fn(button, 'svg_source');
      rust['Icon paths'] = excerpt(button, /^const ARROW_UP:/, /^\];/);
    }
    if (code.includes('pair()')) rust['Pair layout'] = fn(button, 'pair');
    const ref = { Example: tsx('examples/button-' + name), Button: tsx(id === 'rtl' ? 'ui/button-rtl' : 'ui/button') };
    if (id === 'button-group') {
      ref['Button group'] = tsx('ui/button-group');
      ref['Dropdown menu'] = tsx('ui/dropdown-menu');
    }
    if (id === 'rtl') {
      ref['Language selector'] = tsx('language-selector');
      rust['Language selector'] = fn(rtl, 'selector');
    }
    if (id === 'spinner' || id === 'rtl') {
      ref.Spinner = tsx('ui/spinner');
      rust['Animation loop'] = excerpt(fixture + 'viewer-pane.mjs', /^export async function animatePaint/, /^}$/);
    }
    ref['Reference layout'] = excerpt(reference + 'reference.css');
    ref['Reference version and adaptations'] = excerpt(reference + 'README.md', /^## Upstream sources/, /^## Select,/, -2);
    examples['button/' + id] = { rust: { ...rust, ...buttonParts, ...layout }, ref };
  }

  // Every new page exposes one top-level Rust function per example.
  // Read source from the compiled modules, including helpers and renderer code.
  for (const component of documented.filter(id => id !== 'button')) {
    const module = fixture + 'src/viewer_' + component.replaceAll('-', '_') + '.rs';
    const rows = JSON.parse(read(fixture + 'viewer-' + component + '-rows.json'));
    const calls = [...read(module).matchAll(/\.sample\("([\w-]+)", (\w+)\(&?\w*\)\)/g)];
    if (calls.map(m => m[1]).join() !== rows.map(row => row.id).join()) {
      throw Error('Source does not match rows for ' + component);
    }
    for (const [, id, name] of calls) {
      const key = component + '/' + id;
      if (component === 'direction') {
        // Direction embeds card-rtl upstream too. Include its complete source.
        const {rust, ref} = examples['card/rtl'];
        examples[key] = { rust: { ...rust, 'Direction page': excerpt(module) }, ref };
        continue;
      }
      if (key === 'label/field') {
        // The pinned Label page embeds the same full checkout as Field.
        const {rust, ref} = examples['field/demo'];
        examples[key] = {
          rust: { ...rust, 'Label page': fn(module, name), 'Editor focus': fn('crates/core/src/components/view_input.rs', 'editor_target'), 'Label association': excerpt('crates/core/src/components/label.rs', /^pub fn associated_control/, /^#\[cfg\(test\)\]/, -2) },
          ref: { ...ref, Label: tsx('ui/label'), 'Label frame': tsx('label-examples') },
        };
        continue;
      }
      // An example with a file of its own is shown whole, with its imports.
      const file = `${module.slice(0, -'.rs'.length)}/${id.replaceAll('-', '_')}.rs`;
      const whole = existsSync(new URL('../../' + file, here));
      const rust = { Example: whole ? excerpt(file) : fn(module, name) };
      const alias = { 'hover-card/basic': 'demo', 'chart/basic': 'example', 'chart/grid': 'example-grid', 'chart/axis': 'example-axis', 'chart/tooltip': 'example-tooltip', 'chart/legend': 'example-legend', 'chart/tooltip-anatomy': 'tooltip', 'bubble/group': 'group-demo', 'avatar/badge-with-icon': 'badge-icon', 'avatar/sizes': 'size', 'alert/custom-colors': 'colors', 'alert-dialog/small-with-media': 'small-media' };
      const ref = {
        Example: tsx('examples/' + component + '-' + (alias[key] ?? id)),
        Component: component === 'date-picker' ? tsx('ui/calendar') : component === 'data-table' ? tsx('ui/table') : tsx(((['bubble', 'attachment', 'drawer', 'marker', 'message', 'message-scroller'].includes(component) || (component === 'code-block' && id !== 'rtl')) ? 'ui/rhea/' : 'ui/') + component + (id === 'rtl' && !['aspect-ratio', 'avatar', 'breadcrumb', 'calendar', 'card', 'carousel', 'date-picker', 'drawer', 'context-menu', 'data-table', 'collapsible', 'checkbox', 'empty', 'hover-card', 'input', 'input-group', 'input-otp', 'item', 'kbd', 'label', 'menubar', 'native-select', 'navigation-menu', 'pagination', 'popover', 'progress', 'radio-group', 'spinner', 'slider', 'skeleton', 'sidebar', 'separator', 'select', 'tabs'].includes(component) ? '-rtl' : '')),
      };
      if (component === 'alert' || component === 'alert-dialog') {
        if (component === 'alert-dialog') {
          rust['Dialog settings'] = fn(module, 'dialog');
          if (id === 'small-with-media') rust['Small dialog'] = fn(module, 'small');
          if (['media', 'small-with-media', 'destructive', 'rtl'].includes(id)) rust['Media icon'] = fn(module, 'icon');
          rust['WebGPU modal'] = fn('crates/graphics/src/walker.rs', 'paint_alert_dialog');
          rust['WebGPU link'] = fn('crates/graphics/src/walker.rs', 'paint_alert_dialog_link');
          rust['DOM modal'] = fn('crates/web/src/render.rs', 'project_alert_dialog_content');
          rust['DOM styles'] = excerpt('crates/web/styles.css', /^  :where\(\[data-slot="alert-dialog-overlay"\]/, /^}/, -1);
          rust['Dialog API'] = excerpt('crates/core/src/components/alert_dialog.rs', /^impl AlertDialog /, /^}$/);
          ref.Button = tsx(id === 'rtl' ? 'ui/button-rtl' : 'ui/button');
        } else {
          if (['demo', 'rtl'].includes(id)) rust.Messages = fn(module, 'messages');
          if (id === 'action') ref.Button = tsx('ui/button');
          rust['DOM renderer'] = fn('crates/web/src/render.rs', 'render_alert');
          rust['DOM styles'] = excerpt('crates/web/styles.css', /^  :where\(\.alert\) \{/, /^}/, -1);
          rust['WebGPU renderer'] = fn('crates/graphics/src/components/alert.rs', 'paint_alert_container');
          Object.assign(rust, recipe);
          rust['Alert recipe'] = excerpt('crates/style/src/alert.rs');
          rust['Alert API'] = excerpt('crates/core/src/components/alert.rs', /^impl Alert /, /^}$/);
        }
        if (id === 'rtl' || id === 'basic' && component === 'alert-dialog') rust['Preview helper'] = fn(module, 'demo');
        rust['Icon paths'] = excerpt(fixture + 'src/viewer_icons.rs');
        rust['SVG wrapper'] = fn(button, 'svg_source');
      }
      if (component === 'avatar') {
        rust['Avatar API'] = excerpt('crates/core/src/components/avatar.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['DOM avatar'] = excerpt('crates/web/src/render/avatar.rs');
        rust['WebGPU avatar'] = excerpt('crates/graphics/src/walker/avatar.rs');
        rust['Photo sources'] = excerpt(module, /^const SHADCN:/, /^const PRANATHIP:/);
        if (id === 'dropdown') {
          rust['Menu items'] = fn(module, 'menu_model');
          rust['DOM menu'] = fn(module, 'mount_menu');
          rust['Canvas menu'] = fn(module, 'canvas_menu');
          ref.Menu = tsx('ui/dropdown-menu');
        }
      }
      if (component === 'chart') {
        rust['Series data'] = excerpt(module, /^const MONTHS/, /^\];/);
        rust['Chart API'] = excerpt('crates/core/src/components/chart.rs');
        rust['DOM renderer'] = excerpt('crates/web/src/render/chart.rs');
        rust['WebGPU renderer'] = excerpt('crates/graphics/src/components/chart.rs');
      }
      if (component === 'checkbox') {
        rust['Checkbox API'] = excerpt('crates/core/src/components/checkbox.rs');
        rust['DOM renderer'] = fn('crates/web/src/render.rs', 'render_checkbox');
        rust['WebGPU renderer'] = excerpt('crates/graphics/src/components/checkbox.rs');
      }
      if (component === 'code-block') {
        rust['Code Block API'] = excerpt('crates/core/src/components/code_block.rs');
        rust['Headless behavior and syntax'] = excerpt('crates/core/src/headless/code_block.rs');
        rust['Code Block recipe'] = excerpt('crates/style/src/code_block.rs');
        rust['Text and surface properties'] = excerpt('crates/style/src/element.rs');
        rust['DOM renderer'] = excerpt('crates/web/src/render/element_presentation.rs');
        rust['Canvas input'] = excerpt('crates/web/src/canvas/element_presentation.rs');
        rust['WebGPU text'] = excerpt('crates/graphics/src/walker/preformatted.rs');
        ref['Syntax highlighting'] = excerpt(reference + 'use-highlighted-code.ts');
      }
      if (['accordion', 'alert-dialog', 'carousel', 'collapsible', 'command', 'data-table'].includes(component)) {
        rust['View visibility'] = excerpt('crates/core/src/components/view.rs', /^pub\(crate\) fn set_visible/, /^}/);
      }
      if (component === 'collapsible') {
        rust['Collapsible recipe'] = excerpt('crates/style/src/collapsible.rs');
        rust['Collapsible API'] = excerpt('crates/core/src/components/collapsible.rs');
        rust['Toggle behavior'] = fn('crates/core/src/components/disclosure.rs', 'toggle_disclosure');
        rust['DOM trigger'] = fn('crates/web/src/render.rs', 'render_disclosure_trigger');
        rust['WebGPU trigger'] = excerpt('crates/graphics/src/components/accordion.rs');
        rust['Icon paths'] = excerpt(module, /^const UP_DOWN/, /^const ORDER_EN/, -2);
      }
      if (component === 'combobox') {
        rust['WebGPU renderer'] = excerpt('crates/graphics/src/components/combobox.rs');
        rust['Canvas input'] = excerpt('crates/web/src/canvas/combobox.rs');
        rust['Combobox API'] = excerpt('crates/core/src/components/combobox.rs');
        rust['DOM renderer'] = excerpt('crates/web/src/render/combobox.rs');
        rust.Options = excerpt(module, /^const FRAMEWORKS/, /^\];/);
      }
      if (component === 'command') {
        rust['Command API'] = excerpt('crates/core/src/components/command.rs');
        if (!['demo', 'rtl'].includes(id)) {
          rust['DOM dialog'] = fn(module, 'mount_dialogs');
          rust['Canvas dialog'] = fn(module, 'mount_canvas_dialogs');
        }
      }
      if (component === 'data-table') {
        rust['Payments'] = excerpt(module, /^const PAYMENTS/, /^\];/);
        rust['Table API'] = excerpt('crates/core/src/components/data_table.rs');
        rust['Data model'] = excerpt('crates/core/src/headless/data_table.rs');
        rust['Table recipe'] = excerpt('crates/style/src/data_table.rs');
        rust['DOM projection'] = excerpt('crates/web/src/render/live_view.rs');
        rust['Row menu'] = fn(module, 'menu');
        rust['DOM menus'] = fn(module, 'mount_menus');
        rust['Canvas menus'] = fn(module, 'canvas_menus');
        ref.Menu = tsx('ui/dropdown-menu');
      }
      if (component === 'context-menu') {
        rust['Context Menu API'] = excerpt('crates/core/src/components/context_menu.rs');
        rust['DOM surface'] = excerpt('crates/web/src/render/context_menu.rs');
        rust['WebGPU surface'] = excerpt('crates/graphics/src/walker/context_surface.rs');
        rust['Canvas menu'] = excerpt('crates/graphics/src/dropdowns.rs');
        rust['Icon paths'] = excerpt(module, /^const COPY/, /^fn /, -1);
      }
      if (component === 'dropdown-menu' || component === 'menubar') {
        rust['Console routing'] = excerpt('crates/console/src/high_level/overlay.rs', /^use /, /^#\[cfg\(test\)\]/, -1);
        rust['Native routing'] = excerpt('crates/graphics/src/app/overlays.rs', /^use /, /^#\[cfg\(test\)\]/, -1);
        rust['Indicator glyphs'] = excerpt('crates/core/src/components/icon.rs', /^pub mod glyph/, /^\/\/\/ The one tree/, -1);
        rust['Elevation'] = excerpt('crates/style/src/element.rs');
        rust['Menu API and parts'] = excerpt('crates/core/src/components/dropdown_menu.rs');
        rust['Headless menu'] = excerpt('crates/core/src/headless/menu.rs');
        rust['Actions and selection'] = excerpt('crates/core/src/components/dropdown_menu/input.rs');
        rust['Menu recipe'] = excerpt('crates/style/src/dropdown_menu.rs');
        rust['Anchor placement'] = excerpt('crates/core/src/components/overlay/anchor.rs');
        rust['Overlay stack'] = excerpt('crates/core/src/components/overlay.rs');
        rust['DOM anchor'] = excerpt('crates/web/src/render/overlay.rs');
        rust['WebGPU layout'] = excerpt('crates/graphics/src/walker/fixed_layers.rs');
        rust['Canvas input'] = excerpt('crates/web/src/canvas/overlay.rs');
      }
      if (component === 'menubar') {
        rust['Menubar API'] = excerpt('crates/core/src/components/menubar.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Trigger and panel composition'] = excerpt('crates/core/src/components/menubar/shared.rs');
        rust['Roving focus'] = excerpt('crates/core/src/headless/menubar.rs', /^pub\(crate\) struct RovingBar/, /^#\[cfg\(test\)\]/, -2);
        rust['Menubar recipe'] = excerpt('crates/style/src/menubar.rs');
        rust['DOM surface'] = fn('crates/web/src/render/element_presentation.rs', 'surface');
        rust['Expanded fill'] = excerpt('crates/web/styles.css', /^  :where\(\[data-mikui-hover-fill\],/, /^  :where\(\[data-mikui-expanded-fill\]\[aria-expanded/, 2);
        rust['WebGPU surface'] = excerpt('crates/graphics/src/walker.rs', /^        let hover = tree$/, /^        \}\);$/);
        if (['demo', 'submenu', 'radio', 'rtl'].includes(id)) {
          rust['Document labels'] = excerpt(module, /^struct DocumentCopy /, /^const ARABIC:/, -1);
        }
        if (id === 'rtl') rust.Translations = excerpt(module, /^const ARABIC:/, /^fn menu\(/, -1);
        if (id === 'icons') {
          rust['Icon paths'] = excerpt(fixture + 'src/viewer_menubar_icons.rs');
          rust['Icon parser'] = fn(fixture + 'src/viewer_icons.rs','document');
        }
        ref['Dropdown primitives'] = tsx('ui/dropdown-menu-rtl');
        ref['Reference frame'] = tsx('menubar-examples');
      }
      if (component === 'dropdown-menu') {
        ref.Button = tsx(id === 'rtl' ? 'ui/button-rtl' : 'ui/button');
        if (id === 'avatar') ref.Avatar = tsx('ui/avatar');
        if (id === 'rtl') rust.Translations = excerpt(module, /^struct Labels/, /^fn rtl/, -1);
        if (['icons', 'checkboxes-icons', 'radio-icons', 'destructive', 'avatar', 'complex', 'rtl'].includes(id)) {
          rust['Lucide paths'] = excerpt(fixture + 'src/viewer_dropdown_icons.rs');
          rust['Icon parser'] = fn(fixture + 'src/viewer_icons.rs','document');
          rust['SVG wrapper'] = fn(button,'svg_source');
        }
      }
      if (component === 'input' || component === 'input-group') {
        rust['Text field API'] = excerpt('crates/core/src/components/text_field.rs', /^pub use /, /^#\[cfg\(test\)\]/, -1);
        rust['Editing behavior'] = excerpt('crates/core/src/headless/text_edit.rs', /^./, /^#\[cfg\(test\)\]/, -1);
        rust['Input modes'] = fn('crates/web/src/render.rs','configure_text_input');
        rust['DOM editor'] = fn('crates/web/src/render.rs','render_text_field');
        rust['WebGPU editor'] = fn('crates/graphics/src/walker.rs','render_text_field');
        rust['WebGPU style'] = fn('crates/graphics/src/walker.rs','resolve_text_field_style');
        rust['Field recipe'] = excerpt('crates/style/src/field.rs');
        rust['Field composition'] = excerpt('crates/core/src/components/field.rs', /^use /, /^#\[cfg\(test\)\]/, -1);
        ref['Reference frame'] = tsx(component + '-examples');
        ref.Field = tsx(id === 'rtl' ? 'ui/field-rtl' : 'ui/field');
        if (component === 'input-group' || id === 'input-group') {
          rust['Group recipe'] = excerpt('crates/style/src/input_group.rs');
          rust['Editor labels'] = fn('crates/core/src/components/view_input.rs','editor_target');
          rust['Row sizing'] = excerpt('crates/layout/src/flex/measured_row.rs');
          rust['Group layout'] = excerpt('crates/layout/src/flex/input_group.rs');
          rust['Input Group'] = excerpt('crates/core/src/components/input_group.rs');
          rust['Graphics group'] = excerpt('crates/graphics/src/walker/input_group.rs');
          rust['DOM group'] = fn('crates/web/src/render.rs', 'wire_input_group');
          ref.Group = tsx('ui/input-group');
          ref.Input = tsx('ui/input');
        }
        if (component === 'input-group') {
          if (!['text','block-end','spinner','custom'].includes(id)) {
            rust['Icon paths'] = excerpt(fixture + 'src/viewer_input_group_icons.rs');
            rust['Icon parser'] = fn(fixture + 'src/viewer_icons.rs','document');
            rust['SVG wrapper'] = fn(button,'svg_source');
          }
          if (['button','dropdown','block-start','block-end','textarea','custom','rtl'].includes(id)) {
            rust['Action helper'] = fn(button, 'button');
            rust['Button API'] = buttonParts['Button API'];
            ref.Button = tsx('ui/button');
          }
          if (['block-start','block-end','text','textarea','custom','rtl'].includes(id)) {
            rust.Textarea = excerpt('crates/core/src/components/textarea.rs');
            rust['Textarea recipe'] = excerpt('crates/style/src/textarea.rs');
            ref.Textarea = tsx('ui/textarea');
          }
          if (id === 'button') {
            rust['Headless feedback'] = excerpt('crates/core/src/headless/button/feedback.rs');
            rust['Button commands'] = excerpt('crates/core/src/components/element_command.rs');
            rust['Canvas clipboard'] = excerpt('crates/web/src/canvas/element_presentation.rs', /^    fn copy_button_feedback/, /^    }$/);
            rust['DOM clipboard'] = fn('crates/web/src/render/element_presentation.rs', 'copy_button_feedback');
            rust.Popover = excerpt('crates/core/src/components/popover.rs');
            ref.Popover = tsx('ui/popover');
            ref.Clipboard = excerpt(reference + 'use-copy-to-clipboard.ts');
          }
          if (id === 'dropdown') {
            rust.Dropdown = excerpt('crates/core/src/components/dropdown_menu.rs');
            ref.Dropdown = tsx('ui/dropdown-menu');
          }
          if (id === 'kbd') {
            rust.Kbd = excerpt('crates/core/src/components/kbd.rs');
            ref.Kbd = tsx('ui/kbd');
          }
          if (['spinner','rtl'].includes(id)) {
            rust.Spinner = excerpt('crates/core/src/components/spinner.rs');
            ref.Spinner = tsx('ui/spinner');
          }
        }
        if (component === 'input') {
          if (id === 'file') {
            rust['Host stylesheet'] = fn(fixture + 'src/lib.rs','install_component_styles');
            rust['Native chooser styles'] = excerpt('crates/web/styles.css', /::file-selector-button/, /^}/, -1);
            rust['Native file input'] = excerpt('crates/web/src/render/file_input.rs');
            rust['Canvas file picker'] = excerpt('crates/web/src/canvas/file_input.rs');
          }
          if (id === 'form') {
            rust['Form'] = excerpt('crates/core/src/components/form.rs');
            rust['Form behavior'] = excerpt('crates/core/src/headless/form.rs');
            rust['DOM submission'] = excerpt('crates/web/src/render.rs', /let form_role =/, /if let Some\(surface\)/, -1);
            rust['Implicit submission'] = excerpt('crates/web/src/canvas.rs', /^        if key == Key::Enter$/, /^        }$/);
            rust['Canvas validation'] = excerpt('crates/web/src/canvas/element_presentation.rs', /^    pub\(super\) fn element_command/, /^    }$/);
            Object.assign(rust, select());
            ref.Select = tsx('ui/select');
          }
          if (id === 'badge') ref.Badge = tsx('ui/badge');
          if (id === 'button-group') {
            ref.Group = tsx('ui/button-group');
            rust['Button Group'] = excerpt('crates/core/src/components/button_group.rs');
            rust['Joined edges'] = excerpt('crates/graphics/src/walker/button_group.rs');
          }
          if (['button-group','inline','form','fieldgroup'].includes(id)) {
            rust.Button = fn(button,'button');
            ref.Button = tsx('ui/button');
          }
          if (id === 'input-group') rust['Info icon'] = excerpt(fixture + 'src/viewer_icons.rs', /^pub.*const INFO/, /;$/);
        }
      }
      if (component === 'input-otp') {
        rust['Input OTP API'] = excerpt('crates/core/src/components/input_otp.rs', /^pub struct InputOtp /, /^impl Component for InputOtp/, -1);
        rust['Slot composition and updates'] = excerpt('crates/core/src/components/input_otp/slots.rs');
        rust['Headless editor'] = excerpt('crates/core/src/headless/input_otp.rs', /^use |^\/\/!/, /^#\[cfg\(test\)\]/, -1);
        rust['Single-line paste'] = fn('crates/core/src/headless/text_edit.rs', 'strip_line_breaks');
        rust['WebGPU keyboard'] = fn('crates/web/src/canvas.rs', 'apply_focused_text_field_key');
        rust['WebGPU paste'] = fn('crates/web/src/canvas.rs', 'paste_into_focused_text_field');
        rust.Recipe = excerpt('crates/style/src/input_otp.rs');
        rust['Editor projection'] = excerpt('crates/core/src/components/view_input.rs', /^pub struct EditorProjection /, /^#\[derive\(Clone, Copy\)\]/, -2);
        rust['DOM slot bindings'] = fn('crates/web/src/render/live_view.rs', 'wire_editor');
        rust['DOM editor'] = fn('crates/web/src/render.rs', 'render_text_field');
        rust['WebGPU editor'] = fn('crates/graphics/src/walker.rs', 'render_text_field');
        ref['Reference frame'] = tsx('input-otp-examples');
        if (['separator', 'disabled', 'invalid', 'alphanumeric', 'form'].includes(id)) {
          rust['Separator glyph'] = excerpt(module, /^const MINUS:/, /;$/);
          rust['Icon parser'] = fn(fixture + 'src/viewer_icons.rs', 'document');
          rust['SVG wrapper'] = fn(button, 'svg_source');
        }
        if (['pattern', 'form', 'rtl'].includes(id)) {
          rust.Label = excerpt('crates/core/src/components/label.rs', /^pub struct Label /, /^#\[cfg\(test\)\]/, -1);
          rust.Field = excerpt('crates/style/src/field.rs');
          ref.Field = tsx(id === 'rtl' ? 'ui/field-rtl' : 'ui/field');
        }
        if (id === 'form') {
          rust.Card = excerpt('crates/core/src/components/card.rs', /^pub enum CardSize /, /^#\[cfg\(test\)\]/, -1);
          rust['Field groups'] = excerpt('crates/core/src/components/field.rs', /^pub struct FieldGroup /, /^impl Component for FieldGroup/, -1);
          rust['Button API'] = buttonParts['Button API'];
          rust['Icon helper'] = fn(button, 'with_icon');
          rust['Resend glyph'] = excerpt(fixture + 'src/viewer_empty_icons.rs', /^pub.*const REFRESH:/, /;$/);
          ref.Card = tsx('ui/card');
          ref.Button = tsx('ui/button');
        }
      }
      if (component === 'kbd') {
        rust['Keyboard parts'] = excerpt('crates/core/src/components/kbd.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Keycap recipe'] = excerpt('crates/style/src/kbd.rs');
        ref['Reference frame'] = tsx('kbd-examples');
        if (id === 'button' || id === 'tooltip') {
          rust['Button helper'] = fn(button, 'button');
          rust.Button = excerpt('crates/core/src/components/button.rs', /^pub struct Button /, /^#\[cfg\(test\)\]/, -2);
          rust['Button recipe'] = excerpt('crates/style/src/button.rs');
          ref.Button = tsx('ui/button');
        }
        if (id === 'tooltip') {
          rust['Shortcut tooltip'] = excerpt('crates/core/src/components/tooltip.rs', /^pub struct ShortcutTooltip/, /^    pub fn new\(/, -2);
          rust['Tooltip recipe'] = excerpt('crates/style/src/tooltip.rs');
          rust['Button group'] = excerpt('crates/core/src/components/button_group.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
          rust.Timing = excerpt('crates/core/src/headless/preview.rs');
          rust['DOM preview events'] = excerpt('crates/web/src/render/overlay.rs', /^    fn wire_hover/, /^    fn dismiss_hover/, -2);
          rust['Canvas preview events'] = excerpt('crates/web/src/canvas/overlay.rs', /^    fn refresh_timed_anchors/, /^    pub\(super\) fn cancel_timed_anchors/, -2);
          rust['Anchor events'] = excerpt('crates/core/src/components/overlay/hover.rs');
          ref.Tooltip = tsx('ui/tooltip');
          ref['Button group'] = tsx('ui/button-group');
        }
        if (id === 'input-group') {
          for (const helper of ['search_icon', 'graphic']) rust[helper] = fn(fixture + 'src/viewer_input_group.rs', helper);
          rust['Search path'] = excerpt(fixture + 'src/viewer_input_group_icons.rs', /^pub.*const SEARCH:/, /^pub.*const SEARCH:.*;$/);
          rust['Input Group'] = excerpt('crates/core/src/components/input_group.rs');
          rust['Input Group recipe'] = excerpt('crates/style/src/input_group.rs');
          ref['Input Group'] = tsx('ui/input-group');
          ref.Input = tsx('ui/input');
        }
      }
      if (component === 'message') {
        rust['Message parts'] = excerpt('crates/core/src/components/conversation/message.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Content parts'] = excerpt('crates/core/src/components/conversation/content.rs');
        rust['Conversation builders'] = excerpt('crates/core/src/components/conversation.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Row alignment'] = fn('crates/layout/src/flex.rs', 'layout_row_children');
        rust['Thread recipe'] = excerpt('crates/style/src/message.rs');
        rust['Content recipes'] = excerpt('crates/style/src/message_content.rs');
        rust['Column layout'] = fn('crates/layout/src/flex.rs', 'layout_column_children');
        rust['DOM geometry'] = excerpt('crates/web/src/render/view_geometry.rs');
        rust['WebGPU paint'] = fn('crates/graphics/src/walker/preformatted.rs', 'color');
        ref['Reference frame'] = tsx('message-examples');
        ref.Bubble = tsx('ui/rhea/bubble');
        ref.Theme = excerpt(reference + 'rhea-blue.css');
        if (['demo', 'avatar', 'group'].includes(id)) {
          rust['Portraits'] = excerpt(module, /^const RABBIT/, /^const ME/);
          rust.Avatar = excerpt('crates/core/src/components/avatar.rs');
          ref.Avatar = tsx('ui/avatar');
        }
        if (id === 'demo') {
          rust['Marker parts'] = excerpt('crates/core/src/components/marker.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
          rust['Marker semantics'] = excerpt('crates/core/src/headless/marker.rs');
          rust['Marker recipe'] = excerpt('crates/style/src/marker.rs');
          rust['WebGPU shimmer'] = excerpt('crates/graphics/src/walker/shimmer.rs');
          rust['Reaction semantics'] = excerpt('crates/core/src/headless/message.rs');
          rust['Reaction glyphs'] = fn(fixture + 'src/viewer_bubble.rs', 'configure_emoji_labels');
          ref.Marker = tsx('ui/rhea/marker');
        }
        if (id === 'attachment') {
          rust['Workspace asset'] = excerpt(module, /^const WORKSPACE/, /^const WORKSPACE/);
          rust['File glyph'] = excerpt(fixture + 'src/viewer_marker_icons.rs');
          ref.Attachment = tsx('ui/rhea/attachment');
        }
        if (['actions', 'attachment'].includes(id)) {
          rust['Button API'] = buttonParts['Button API'];
          rust['Icon paths'] = excerpt(module, /^const COPY/, /^const DOWNLOAD/);
          rust['Icon parser'] = fn(fixture + 'src/viewer_icons.rs', 'document');
          if (id === 'actions') rust['Retry glyph'] = excerpt(fixture + 'src/viewer_empty_icons.rs');
          ref.Button = tsx('ui/rhea/button');
        }
      }
      if (component === 'message-scroller') {
        rust['Scroller composition'] = excerpt('crates/core/src/components/message_scroller.rs');
        rust['Headless behavior'] = excerpt('crates/core/src/headless/message_scroller.rs');
        rust['Scroller recipe'] = excerpt('crates/style/src/message_scroller.rs');
        rust['Scroll projection'] = excerpt('crates/core/src/components/scroll_projection.rs');
        rust['DOM scrolling'] = excerpt('crates/web/src/render/scroll_projection.rs');
        rust['WebGPU scrolling'] = excerpt('crates/web/src/canvas.rs', /if remaining > 0 && !output\.scroll_viewports/, /self.hit_tests = output.hit_tests/, -1);
        rust['Bubble composition'] = excerpt('crates/core/src/components/conversation/content.rs', /^impl Bubble /, /^}/);
        rust['Bubble recipe'] = excerpt('crates/style/src/message_content.rs', /^pub fn bubble/, /^}/);
        if (id === 'group-chat') {
          rust['DOM paints'] = excerpt('crates/web/src/render/element_presentation.rs', /^pub\(super\) fn paint/, /^}/);
          rust['WebGPU paints'] = fn('crates/graphics/src/walker/preformatted.rs', 'color');
        }
        ref['Reference frame'] = tsx('message-scroller-examples');
        const upstream = 'vendor/shadcn-react/message-scroller';
        ref['Scroller parts'] = tsx(upstream + '/components');
        ref['Scroller controller'] = excerpt(reference + upstream + '/use-message-scroller-controller.ts');
        ref['Scroll commands'] = excerpt(reference + upstream + '/use-message-scroller-commands.ts');
        ref['Scroll geometry'] = excerpt(reference + upstream + '/geometry.ts');
        ref['Stores and subscriptions'] = excerpt(reference + upstream + '/stores.ts');
        ref.Message = tsx('ui/rhea/message');
        ref.Bubble = tsx('ui/rhea/bubble');
        ref.Card = tsx('ui/rhea/card');
        ref.Button = tsx('ui/rhea/button');
        ref.Theme = excerpt(reference + 'rhea-blue.css');
        const composer = ['demo', 'previous-context', 'streaming'].includes(id);
        if (composer || id === 'animation') {
          rust['Chat controls'] = excerpt('crates/core/src/components/message_scroller/chat.rs');
          rust['Chat state'] = excerpt('crates/core/src/headless/message_scroller/chat.rs');
          rust['View events and delayed ticks'] = excerpt('crates/core/src/components/view_input.rs', /^pub enum ViewEvent/, /^pub struct ViewInput/, -2);
          rust['DOM timer routing'] = excerpt('crates/web/src/render/view_input.rs', /^    (?:pub\(super\) )?fn change\(/, /^    }/);
          rust['WebGPU control routing'] = excerpt('crates/web/src/canvas/view_input.rs', /^    pub\(super\) fn dispatch_view_control\(/, /^    }/);
          rust['WebGPU timer routing'] = excerpt('crates/web/src/canvas/view_input.rs', /^    fn schedule_view_tick\(/, /^    }/);
          rust['Browser timer'] = fn('crates/web/src/utils.rs', 'after_delay');
          rust['Button API'] = buttonParts['Button API'];
          if (id !== 'previous-context') {
            rust['Empty parts'] = excerpt('crates/core/src/components/empty.rs');
            rust['Empty recipe'] = excerpt('crates/style/src/empty.rs');
            ref.Empty = tsx('ui/rhea/empty');
          }
          ref['Chat import bridge'] = excerpt(reference + 'message-scroller-scripted-chat.ts');
          const helpers = reference + 'vendor/shadcn-helpers/';
          ref['Chat builder'] = excerpt(helpers + 'core/chat.ts');
          ref['AI SDK chat adapter'] = excerpt(helpers + 'ai-sdk/chat.ts');
          ref['AI SDK chunk format'] = excerpt(helpers + 'ai-sdk/format.ts');
          ref['Local stream'] = excerpt(helpers + 'core/stream.ts');
          ref['Stream event lowering'] = excerpt(helpers + 'core/lower.ts');
          ref['Stream chunk timing'] = excerpt(helpers + 'core/utils.ts');
        }
        if (composer) {
          rust['Scripted transcript'] = fn(module, 'scripted_chat');
          rust['Composer menu glyphs'] = excerpt(module, /^const PAPERCLIP:/, /^const GLOBE:/);
          rust['Composer menu API'] = excerpt('crates/core/src/components/dropdown_menu.rs', /^    pub fn prefer_above\(/, /^    }/);
          rust['Popup placement'] = fn('crates/core/src/components/overlay/anchor.rs', 'place');
          ref['Read-only composer'] = tsx('ui/rhea/input-group');
          ref['Composer menu'] = tsx('ui/rhea/dropdown-menu');
          ref['Reset tooltip'] = tsx('ui/rhea/tooltip');
        }
        if (id === 'previous-context') {
          rust['Context controls'] = excerpt('crates/core/src/components/message_scroller/context.rs');
          rust['Headless slider'] = excerpt('crates/core/src/headless/slider.rs');
          rust['Slider recipe'] = excerpt('crates/style/src/slider.rs');
          ref['Peek slider'] = tsx('ui/rhea/slider');
        }
        if (id === 'animation') {
          rust['Motion controls'] = excerpt('crates/core/src/components/message_scroller/motion.rs');
          rust['Motion state'] = excerpt('crates/core/src/headless/message_scroller/motion.rs');
          rust['Motion presentation'] = excerpt('crates/style/src/element.rs', /^pub struct PaintMotion/, /^}/);
          rust['DOM motion projection'] = excerpt('crates/web/src/render/view_geometry.rs', /^pub\(super\) fn project/, /^}/);
          rust['WebGPU paint offsets'] = fn('crates/graphics/src/walker.rs', 'apply_paint_offsets');
          rust['WebGPU motion projection'] = fn('crates/graphics/src/walker.rs', 'walk_node');
          rust['Choice menu'] = excerpt('crates/core/src/components/dropdown_menu.rs', /^impl DropdownMenu /, /^}/);
          rust['Selected option projection'] = excerpt('crates/core/src/components/dropdown_menu/input.rs', /^pub\(super\) fn project/, /^}/);
          rust['Choice routing'] = excerpt('crates/core/src/components/dropdown_menu/input.rs', /^pub\(super\) fn handle/, /^}/);
          ref['Preset select'] = tsx('ui/rhea/select');
        }
        if (id === 'anchoring' || id === 'group-chat') {
          rust['Turn controls'] = excerpt('crates/core/src/components/message_scroller/turns.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
          rust['DOM control mounting'] = excerpt('crates/web/src/render/view_input.rs', /^pub\(super\) fn wire/, /^}/);
          rust['Button API'] = buttonParts['Button API'];
        }
        if (id === 'anchoring') {
          rust['Empty parts'] = excerpt('crates/core/src/components/empty.rs');
          rust['Empty recipe'] = excerpt('crates/style/src/empty.rs');
          ref.Empty = tsx('ui/rhea/empty');
          ref['Anchor role toggle group'] = tsx('ui/rhea/toggle-group');
          ref['Toggle recipe'] = tsx('ui/rhea/toggle');
        }
        if (['anchoring', 'group-chat', 'opening-position', 'load-history'].includes(id)) {
          rust['Scroller controls'] = excerpt('crates/core/src/components/message_scroller/controls.rs');
        }
        if (id === 'opening-position') {
          rust['Headless tabs'] = excerpt('crates/core/src/headless/tabs.rs');
          ref['Opening position tabs'] = tsx('ui/rhea/tabs');
        }
        if (id === 'group-chat' || id === 'load-history') {
          rust['Marker parts'] = excerpt('crates/core/src/components/marker.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
          rust['Marker recipe'] = excerpt('crates/style/src/marker.rs');
          ref.Marker = tsx('ui/rhea/marker');
          ref['Reset tooltip'] = tsx('ui/rhea/tooltip');
        }
        if (id === 'load-history') {
          ref['Toast host'] = excerpt(reference + 'reference.tsx', /^createRoot\(root\)\.render\(/, /^\)$/);
        }
        if (id === 'commands') ref['Command menu'] = tsx('ui/rhea/dropdown-menu');
        if (id === 'visibility') ref['Outline preview'] = tsx('ui/rhea/hover-card');
        if (['demo', 'anchoring', 'previous-context', 'streaming', 'animation', 'scrollable'].includes(id)) {
          ref['Animated messages'] = tsx('ui/rhea/message-animated');
          ref['Animation presets'] = excerpt(reference + 'message-animations.ts');
        } else if (['commands', 'load-history', 'visibility'].includes(id)) {
          ref['Static transcript builder'] = excerpt(reference + 'message-scroller-chat.ts');
        }
      }
      if (component === 'marker') {
        rust['Marker parts'] = excerpt('crates/core/src/components/marker.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Message semantics'] = excerpt('crates/core/src/headless/marker.rs');
        rust['DOM text wrapping'] = excerpt('crates/web/styles.css', /^  :where\(a\.no-underline\)/, /^  :where\(\.wrap-anywhere\)/);
        rust['Marker recipe'] = excerpt('crates/style/src/marker.rs');
        ref['Reference frame'] = tsx('marker-examples');
        ref.Theme = excerpt(reference + 'rhea-blue.css');
        if (['demo', 'border', 'icon', 'link-button'].includes(id)) {
          rust['Icon paths'] = excerpt(fixture + 'src/viewer_marker_icons.rs');
          rust['Icon parser'] = fn(fixture + 'src/viewer_icons.rs', 'document');
        }
        if (['demo', 'shimmer', 'status'].includes(id)) {
          rust['Animation loop'] = excerpt(fixture + 'viewer-pane.mjs', /^export async function animatePaint/, /^}$/);
        }
        if (['demo', 'shimmer', 'link-button'].includes(id)) {
          rust['WebGPU text decorations'] = excerpt('crates/graphics/src/walker.rs', /^    let first_glyph = ctx.scene/, /^    if slot.is_some\(\)/, -1);
        }
        if (['demo', 'shimmer'].includes(id)) {
          rust['DOM shimmer'] = excerpt('crates/web/styles.css', /^  @keyframes mikui-shimmer/, /^  :where\(a\[data-mikui-hover-fill/, -1);
          rust['WebGPU shimmer'] = excerpt('crates/graphics/src/walker/shimmer.rs');
          ref.Shimmer = excerpt(reference + 'shadcn-tailwind.css', /^\/\* shimmer \*\//, /^@utility shimmer-once/, -2);
        }
        if (['demo', 'status'].includes(id)) {
          rust.Spinner = excerpt('crates/core/src/components/spinner.rs');
          rust['WebGPU spinner'] = excerpt('crates/graphics/src/components/spinner.rs');
          ref.Spinner = tsx('ui/rhea/spinner');
        }
        if (id === 'link-button') {
          rust['Row anchors'] = excerpt(fixture + 'viewer-pane.mjs', /^export async function installRowAnchors/, /^}$/);
          rust['Link semantics'] = excerpt('crates/core/src/headless/link.rs');
          rust['Button semantics'] = excerpt('crates/core/src/headless/button.rs', /^pub struct PressAction/, /^}$/);
          rust['Button parts'] = fn('crates/core/src/components/view_input.rs', 'button_view');
          rust['DOM actions'] = excerpt('crates/web/src/render.rs', /^            if button.is_some\(\) \{/, /^            if let Some\(mikui_core::headless::form::Role::Scope/, -1);
          rust['WebGPU activation'] = excerpt('crates/graphics/src/pointer.rs', /^impl KeyboardActivation/, /^}$/);
          rust.Revert = fn(module, 'revert');
          rust.Notification = excerpt(fixture + 'src/viewer_toast.rs');
        }
      }
      if (component === 'progress') {
        rust.Builder = excerpt('crates/core/src/components/progress.rs', /^pub struct Progress/, /^#\[cfg\(test\)\]/, -2);
        rust['Progress parts'] = excerpt('crates/core/src/components/progress/composed.rs', /^\/\/! Lower/, /^#\[cfg\(test\)\]/, -2);
        rust['Headless behavior'] = excerpt('crates/core/src/headless/progress.rs');
        rust['Progress recipe'] = excerpt('crates/style/src/progress.rs');
        rust['DOM updates'] = excerpt('crates/web/src/render/live_view.rs', /^impl Output /, /^}/);
        ref['Reference frame'] = tsx('progress-examples');
        if (['demo', 'controlled'].includes(id)) {
          rust['One-shot timer'] = excerpt('crates/core/src/components/view_input.rs', /^pub struct DelayedTick/, /^pub struct ViewInput/, -3);
          rust['DOM timer'] = excerpt('crates/web/src/render/view_input.rs', /^    fn schedule_tick/, /^    }/);
          rust['Late mounts'] = excerpt('crates/web/src/canvas/view_input.rs', /^    pub\(super\) fn schedule_windowed_ticks/, /^    }/);
          rust['WebGPU timer'] = excerpt('crates/web/src/canvas/view_input.rs', /^    fn schedule_view_tick/, /^    }/);
        }
        if (id === 'controlled') {
          rust.Binding = excerpt('crates/core/src/components/progress/controlled.rs', /^\/\/! Bind/, /^#\[cfg\(test\)\]/, -2);
          rust['Slider parts'] = excerpt('crates/core/src/components/slider/rail.rs');
          rust['Slider builder'] = excerpt('crates/core/src/components/slider.rs', /^pub struct Slider/, /^impl Default for Slider/, -2);
          rust['Slider behavior'] = excerpt('crates/core/src/headless/slider.rs', /^\/\/! Headless/, /^#\[cfg\(test\)\]/, -2);
          rust['Slider recipe'] = excerpt('crates/style/src/slider.rs');
          rust['DOM dragging'] = fn('crates/web/src/render/view_input.rs', 'wire_drag');
          rust['WebGPU input'] = excerpt('crates/web/src/canvas/view_input.rs', /^    pub\(super\) fn begin_view_drag/, /^    fn schedule_view_tick/, -2);
          ref.Slider = tsx('ui/slider');
          ref['Original scalar example'] = tsx('upstream/progress-controlled');
          ref['Slider adaptation'] = excerpt(reference + 'README.md', /^## Progress$/, /^## Questionnaire$/, -2);
        }
      }
      if (component === 'questionnaire') {
        rust.Builder = excerpt('crates/core/src/components/questionnaire.rs');
        rust['Questionnaire parts'] = excerpt('crates/core/src/components/questionnaire/parts.rs');
        rust['Questionnaire binding'] = excerpt('crates/core/src/components/questionnaire/input.rs');
        rust['Headless behavior'] = excerpt('crates/core/src/headless/questionnaire.rs');
        rust['Keyboard behavior'] = excerpt('crates/core/src/headless/questionnaire/keyboard.rs');
        rust['Accessibility semantics'] = excerpt('crates/core/src/headless/questionnaire/semantics.rs');
        rust['Questionnaire recipe'] = excerpt('crates/style/src/questionnaire.rs');
        rust['DOM input'] = excerpt('crates/web/src/render/view_input.rs', /^pub\(super\) fn wire\(/, /^}$/);
        rust['WebGPU input'] = excerpt('crates/web/src/canvas/view_input.rs', /^    pub\(super\) fn dispatch_view_control/, /^    }$/);
        rust['DOM projection'] = excerpt('crates/web/src/render/view_input.rs', /^    (?:pub\(super\) )?fn change\(/, /^    }$/);
        rust['WebGPU notification queue'] = fn('crates/web/src/canvas/view_input.rs', 'dispatch');
        rust['WebGPU Tab navigation'] = fn('crates/web/src/canvas.rs', 'include_tab_position');
        if (id === 'animated') rust['Motion preference'] = fn(fixture + 'src/lib.rs', 'read_motion_preference');
        rust['Read an answer'] = fn(module, 'answer');
        if (id === 'demo' || id === 'multiple' || id === 'resume') rust['Read multiple answers'] = fn(module, 'answer_list');
        rust['Submission notification'] = fn(module, 'notify_submission');
        rust['Notification mount'] = excerpt(fixture + 'src/viewer_toast.rs');
        rust['Notification viewport'] = excerpt('crates/web/src/toast/rows/viewport.rs');
        ref.Button = tsx('ui/button');
        ref['Reference frame'] = tsx('questionnaire-examples');
        ref['Toast host'] = excerpt(reference + 'reference.tsx', /questionnaire.*<Toaster /, /questionnaire.*<Toaster /);
        ref['Reference provenance'] = excerpt(reference + 'README.md', /^## Questionnaire$/, /^## Radio Group$/, -2);
        const upstream = reference + 'vendor/shadcn-react/questionnaire/';
        ref['Questionnaire exports'] = excerpt(upstream + 'index.ts');
        ref['Questionnaire parts'] = excerpt(upstream + 'components.tsx');
        ref['Questionnaire context'] = excerpt(upstream + 'context.ts');
        ref['Questionnaire types'] = excerpt(upstream + 'types.ts');
        ref['Ordered item collection'] = excerpt(upstream + 'collection.ts');
        ref['Questionnaire utilities'] = excerpt(upstream + 'utils.ts');
        ref['Form and keyboard behavior'] = excerpt(upstream + 'use-questionnaire-root.ts');
        ref['Active item behavior'] = excerpt(upstream + 'use-questionnaire-item.ts');
        ref['Choice behavior'] = excerpt(upstream + 'use-questionnaire-choice.ts');
        ref['Freeform behavior'] = excerpt(upstream + 'use-questionnaire-input.ts');
        ref['Render helper'] = excerpt(reference + 'vendor/shadcn-react/use-render/index.ts');
        if (id === 'shortcuts') {
          rust['Select API and parts'] = excerpt('crates/core/src/components/select.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
          rust['Headless selection'] = excerpt('crates/core/src/headless/select.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
          rust['Select recipe'] = excerpt('crates/style/src/native_select.rs');
          ref['Native Select'] = tsx('ui/native-select');
        }
        if (id === 'card' || id === 'validation') ref.Card = tsx('ui/card');
        if (id === 'dialog') {
          rust['Overlay behavior'] = excerpt('crates/core/src/components/overlay.rs');
          rust['DOM overlay'] = excerpt('crates/web/src/render/overlay.rs');
          rust['WebGPU overlay'] = excerpt('crates/web/src/canvas/overlay.rs');
          ref.Dialog = tsx('ui/dialog');
        }
      }
      if (component === 'resizable') {
        rust['Headless behavior'] = excerpt('crates/core/src/headless/resizable.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['DOM host'] = excerpt('crates/web/src/resizable.rs');
        rust['DOM mount'] = fn(module, 'mount_splits');
        rust['Split configuration'] = fn(module, 'split_config');
        rust['Authored class value'] = fn(module, 'authored');
        rust['Missing WebGPU host'] = excerpt(fixture + 'viewer-pane.mjs', /^const noCanvasHost/, /^]\);/);
        ref['Reference frame'] = tsx('resizable-examples');
        ref['Reference provenance'] = excerpt(reference + 'README.md', /^## Resizable$/);
      }
      if (component === 'scroll-area') {
        rust['Scroll Area API'] = excerpt('crates/core/src/components/scroll_area.rs');
        rust['Separator API'] = excerpt('crates/core/src/components/separator.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['DOM renderer'] = excerpt('crates/web/src/render/scroll_area.rs', /^\/\/\/ Gives `root` its classes/, /^#\[cfg\(test\)\]/, -2);
        rust['DOM styles'] = excerpt('crates/web/styles.css');
        rust['WebGPU renderer'] = fn('crates/graphics/src/walker.rs', 'render_scroll_area');
        if (id !== 'horizontal-demo') ref.Separator = tsx('ui/separator');
      }
      if (component === 'select') {
        Object.assign(rust, select());
        ref.Select = tsx('ui/select');
        if (id === 'align-item') {
          rust['Align Item switch'] = excerpt(module, /^const ALIGN_SELECT/, /^fn groups\(/, -2);
        }
        ref['Reference frame'] = tsx('select-examples');
        if (id === 'align-item') Object.assign(ref, { Field: tsx('ui/field'), Switch: tsx('ui/switch'), Label: tsx('ui/label') });
        if (id === 'invalid') ref.Field = tsx('ui/field');
      }
      if (component === 'separator') {
        rust['Separator API'] = excerpt('crates/core/src/components/separator.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['DOM renderer'] = fn('crates/web/src/render.rs', 'render_separator');
        rust['DOM styles'] = excerpt('crates/web/styles.css');
        rust['WebGPU renderer'] = excerpt('crates/graphics/src/bridge.rs', /^    pub struct SeparatorRenderer;/, /^    }$/);
      }
      if (component === 'sheet') {
        rust['Headless behavior'] = excerpt('crates/core/src/headless/sheet.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['DOM host'] = excerpt('crates/web/src/sheet.rs');
        rust['DOM mount'] = fn(module, 'mount_sheets');
        rust['Panel configuration'] = fn(module, 'panel_config');
        rust['Missing WebGPU host'] = excerpt(fixture + 'viewer-pane.mjs', /^const noCanvasHost/, /^]\);/);
        ref['Reference frame'] = tsx('sheet-examples');
        ref.Button = tsx(id === 'rtl' ? 'ui/button-rtl' : 'ui/button');
        if (id === 'demo') Object.assign(ref, { Input: tsx('ui/input'), Label: tsx('ui/label') });
        if (id === 'rtl') Object.assign(ref, { Input: tsx('ui/input'), Field: tsx('ui/field-rtl') });
      }
      if (component === 'sidebar') {
        rust['Headless behavior'] = excerpt('crates/core/src/headless/sidebar.rs', /^use |^\/\/\/ Physical/, /^#\[cfg\(test\)\]/, -2);
        rust['DOM host'] = excerpt('crates/web/src/sidebar.rs');
        rust['DOM mount'] = fn(module, 'mount_sidebar');
        rust['Team selection'] = fn(module, 'select_team');
        rust['Retained Button update'] = excerpt('crates/web/src/live_update.rs', /pub fn set_button_state\(/, /^    }/);
        rust.Navigation = fn(module, 'navigation');
        rust['Menu callback'] = excerpt('crates/core/src/components/dropdown_menu.rs', /pub fn on_select\(/, /^    }/);
        rust.Icons = excerpt(fixture + 'src/viewer_sidebar_icons.rs');
        rust['Missing WebGPU host'] = excerpt(fixture + 'viewer-pane.mjs', /^const noCanvasHost/, /^]\);/);
        ref['Reference frame'] = tsx('sidebar-examples');
        Object.assign(ref, { Avatar: tsx('ui/avatar'), Collapsible: tsx('ui/collapsible'),
          'Dropdown Menu': tsx('ui/dropdown-menu'), Sheet: tsx('ui/sheet'), Tooltip: tsx('ui/tooltip'),
          'Mobile hook': excerpt(fixture + 'viewer-reference/use-mobile.ts') });
      }
      if (component === 'skeleton') {
        rust.Component = excerpt('crates/core/src/components/skeleton.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['DOM host'] = excerpt('crates/web/src/render.rs', /^fn render_skeleton\(/, /^}/);
        rust['Generated values'] = excerpt('crates/style/src/measured/shadcn_nova/skeleton.rs');
        rust['DOM rules'] = excerpt('crates/web/styles.css', /^\/\* generated: skeleton, start/, /^\/\* generated: skeleton, end/);
        rust['WebGPU host'] = excerpt('crates/graphics/src/components/skeleton.rs', /^pub fn skeleton/, /^}/);
        rust['WebGPU pulse'] = excerpt('crates/graphics/src/components/skeleton.rs', /^pub\(crate\) fn paint\(/, /^}/);
        rust['WebGPU renderer'] = excerpt('crates/graphics/src/bridge.rs', /^    pub struct SkeletonRenderer;/, /^    }$/);
        rust['WebGPU animation'] = excerpt(fixture + 'viewer-pane.mjs', /^export async function animatePaint/, /^}/);
        rust['WebGPU clock'] = excerpt('crates/web/src/canvas.rs', /pub fn set_animation_time\(/, /^    }/);
        ref['Reference frame'] = tsx('skeleton-examples');
        if (id === 'card') ref.Card = tsx('ui/card');
      }
      if (component === 'slider') {
        rust['Shared builder'] = fn(module, 'slider');
        rust['Width classes'] = fn(module, 'horizontal');
        rust.Component = excerpt('crates/core/src/components/slider.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Core parts'] = excerpt('crates/core/src/components/slider/parts.rs');
        rust['Headless values'] = excerpt('crates/core/src/headless/slider_values.rs');
        rust['Generated values'] = excerpt('crates/style/src/measured/shadcn_nova/slider.rs');
        rust['DOM host'] = excerpt('crates/web/src/render/slider.rs');
        rust['DOM input'] = excerpt('crates/web/src/render/view_input.rs', /^pub\(super\) fn wire\(/, /^}$/);
        rust['WebGPU host'] = excerpt('crates/web/src/canvas/sliders.rs');
        rust['WebGPU input'] = excerpt('crates/web/src/canvas/view_input.rs', /^    pub\(super\) fn dispatch_view_control/, /^    }$/);
        if (id === 'controlled') {
          rust['Labelled range'] = excerpt('crates/core/src/components/slider/range.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
          rust['Readout format'] = fn(module, 'readout');
        }
        ref['Reference frame'] = tsx('slider-examples');
        if (id === 'controlled') ref.Label = tsx('ui/label');
      }
      if (component === 'switch') {
        rust.Component = excerpt('crates/core/src/components/switch.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust.Activation = fn('crates/core/src/components/toggle.rs', 'activate');
        rust['Generated values'] = excerpt('crates/style/src/measured/shadcn_nova/switch.rs');
        rust['DOM host'] = excerpt('crates/web/src/render.rs', /^fn render_toggle\(/, /^}/);
        rust['DOM rules'] = excerpt('crates/web/styles.css', /^\/\* generated: switch, start/, /^\/\* generated: switch, end/);
        rust['WebGPU host'] = excerpt('crates/graphics/src/components/toggle.rs', /^pub struct ToggleRegions/, /^#\[cfg\(test\)\]/, -2);
        rust['Field labelling'] = excerpt('crates/core/src/components/field.rs', /^impl Field \{/, /^}/);
        if (id === 'choice-card') {
          rust['Card values'] = excerpt('crates/style/src/measured/shadcn_nova/choice_card.rs');
          rust['Card rules'] = excerpt('crates/web/styles.css', /^\/\* generated: choice-card, start/, /^\/\* generated: choice-card, end/);
        }
        ref['Reference frame'] = tsx('switch-examples');
        if (id === 'demo') ref.Label = tsx('ui/label');
        if (['description', 'choice-card', 'disabled', 'invalid', 'sizes', 'rtl'].includes(id)) ref.Field = tsx(id === 'rtl' ? 'ui/field-rtl' : 'ui/field');
        if (id === 'rtl') Object.assign(rust, { 'State across languages': fn(module, 'query_with_state') });
      }
      if (component === 'tabs') {
        rust.Component = excerpt('crates/core/src/components/tabs.rs', /^\/\/!/, /^#\[cfg\(test\)\]/, -2);
        rust['Core parts'] = excerpt('crates/core/src/components/tabs/parts.rs');
        rust['Headless tabs'] = excerpt('crates/core/src/headless/tabs.rs');
        rust['Generated values'] = excerpt('crates/style/src/measured/shadcn_nova/tabs.rs');
        rust['DOM host'] = excerpt('crates/web/src/render/tabs.rs');
        rust['DOM rules'] = excerpt('crates/web/styles.css', /^\/\* generated: tabs, start/, /^\/\* generated: tabs-icon, end/);
        rust['WebGPU host'] = excerpt('crates/graphics/src/walker/tabs.rs');
        if (id === 'demo' || id === 'rtl') {
          rust.Card = excerpt('crates/core/src/components/card.rs', /^impl Card /, /^}$/);
          ref.Card = tsx('ui/card');
        }
        if (id === 'rtl') rust['Page address'] = excerpt('crates/mikui/src/page.rs', /^\/\/!/, /^#\[cfg\(test\)\]/, -2);
        // The right-to-left wrapper stands outside ui/, whose files are locked by digest.
        if (id === 'rtl') ref.Component = tsx('tabs-rtl');
        ref['Reference frame'] = tsx('tabs-examples');
      }
      if (component === 'spinner') {
        rust.Component = excerpt('crates/core/src/components/spinner.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        // A loading Button or a Badge builds its spinner as an adornment.
        const adorned = id === 'button' || id === 'badge';
        rust['DOM host'] = fn('crates/web/src/render.rs', adorned ? 'add_button_adornment' : 'render_spinner');
        rust['DOM spinner'] = fn('crates/web/src/render.rs', 'spinner_element');
        if (id === 'badge') rust['DOM Badge'] = fn('crates/web/src/render.rs', 'render_badge');
        rust['WebGPU renderer'] = excerpt('crates/graphics/src/components/spinner.rs', /^pub\(crate\) struct SpinnerRenderer;/);
        rust['WebGPU animation'] = excerpt(fixture + 'viewer-pane.mjs', /^export async function animatePaint/, /^}/);
        rust['WebGPU clock'] = excerpt('crates/web/src/canvas.rs', /pub fn set_animation_time\(/, /^    }/);
        // Buttons and Badges mount no Spinner: their own renderers call the shared painter.
        if (adorned) {
          rust.Component = excerpt(`crates/core/src/components/${id}.rs`, /^use /, /^#\[cfg\(test\)\]/, -2);
          rust['WebGPU spinner paint'] = excerpt('crates/graphics/src/components/spinner.rs', /^pub\(crate\) fn paint\(/);
        }
        if (id === 'button') rust['WebGPU renderer'] = fn('crates/graphics/src/walker.rs', 'render_button');
        if (id === 'badge') {
          rust['WebGPU renderer'] = excerpt('crates/graphics/src/bridge.rs', /^    pub struct BadgeRenderer;/, /^    }$/);
          rust['WebGPU Badge paint'] = excerpt('crates/graphics/src/components/badge_nova.rs', /^pub\(crate\) fn paint\(/, /^}/);
        }
        ref['Reference frame'] = tsx('spinner-examples');
        if (id === 'custom') ref.Component = excerpt(reference + 'examples/spinner-custom.tsx', /^function Spinner/, /^}/);
        const holders = {demo: ['item'], rtl: ['item'], button: ['button'], badge: ['badge'],
          'input-group': ['input-group'], empty: ['empty', 'button']}[id] ?? [];
        for (const name of holders) ref[name] = tsx('ui/' + name);
      }
      if (component === 'radio-group') {
        rust['Radio Group parts'] = excerpt('crates/core/src/components/radio_group/fields.rs');
        rust['Headless behavior'] = excerpt('crates/core/src/headless/radio_group.rs');
        rust['Radio Group recipe'] = excerpt('crates/style/src/radio_group.rs');
        rust['DOM input'] = excerpt('crates/web/src/render/view_input.rs', /^pub\(super\) fn wire\(/, /^}$/);
        rust['WebGPU input'] = excerpt('crates/web/src/canvas/view_input.rs', /^    pub\(super\) fn dispatch_view_control/, /^    }$/);
        ref['Reference frame'] = tsx('radio-group-examples');
        ref['Reference provenance'] = excerpt(reference + 'README.md', /^## Radio Group$/);
        if (id === 'demo') {
          rust['Standalone label recipe'] = excerpt('crates/style/src/label.rs');
          ref.Label = tsx('ui/label');
        } else {
          ref.Field = tsx(id === 'rtl' ? 'ui/field-rtl' : 'ui/field');
        }
        if (id === 'description' || id === 'rtl') {
          rust['Spacing examples'] = fn(module, 'spacing');
          rust['Spacing labels'] = excerpt(module, /^const SPACING\s*:/, /^fn spacing\(/, -2);
        }
        if (id === 'rtl') {
          rust['Saved spacing'] = fn(module, 'saved_spacing');
          rust['Preserve spacing on language change'] = fn(module, 'query_with_spacing');
          rust['Language changes'] = fn(rtl, 'select_language_with_query');
          ref['Direction provider'] = excerpt(reference + 'reference.tsx', /^function LanguagePreview\(/, /^const buttonExamples/, -2);
        }
      }
      if (component === 'popover') {
        rust.Trigger = fn(module, 'popover');
        rust['Button helper'] = fn(button, 'button');
        rust['Popover parts'] = excerpt('crates/core/src/components/popover/content.rs');
        rust['Headless behavior'] = excerpt('crates/core/src/headless/popover.rs');
        rust['Popover recipe'] = excerpt('crates/style/src/popover.rs');
        rust.Placement = excerpt('crates/core/src/components/overlay/anchor.rs');
        rust['Canvas Tab'] = excerpt('crates/web/src/canvas/overlay.rs', /fn close_overlay_on_tab\(/, /^    }/);
        rust['DOM focus'] = excerpt('crates/web/src/render/overlay.rs', /fn dismiss_exited_scopes\(/, /^    }/);
        rust['DOM Tab order'] = excerpt('crates/web/src/modal_focus.rs');
        rust['DOM opening focus'] = excerpt('crates/web/src/render/overlay.rs', /^    fn focus\(&self, id:/, /^    }/);
        rust['Native link focus'] = excerpt('crates/web/src/canvas/overlay.rs', /fn reconcile_overlay_link_focus\(/, /^    }/);
        rust['DOM relationships'] = excerpt('crates/web/src/render/overlay.rs', /^impl Panel /, /^    }$/);
        ref.Button = tsx(id === 'rtl' ? 'ui/button-rtl' : 'ui/button');
        ref['Reference frame'] = tsx('popover-examples');
        if (id !== 'basic') {
          rust['Group layout'] = excerpt('crates/core/src/components/popover/layout.rs');
          rust['Group recipe'] = excerpt('crates/style/src/popover_layout.rs');
        }
        if (['demo', 'basic', 'form'].includes(id)) rust.Header = fn(module, 'dimensions');
        if (id === 'demo' || id === 'form') {
          rust.Editor = fn(module, 'editor');
          rust['Field columns'] = excerpt('crates/core/src/components/field.rs', /^    pub\(crate\) fn inline_columns/, /^    }$/);
          rust['DOM editor initialization'] = excerpt('crates/web/src/render/overlay.rs', /^    fn initialize_editors/, /^    }$/);
          rust['WebGPU focus'] = excerpt('crates/web/src/canvas/overlay.rs', /^    pub\(super\) fn focus_overlay_target/, /^    }$/);
          rust.Field = excerpt('crates/core/src/components/field.rs', /^impl LowerToTree for Field /, /^}$/);
          rust.Input = excerpt('crates/core/src/components/text_field.rs', /^impl TextField /, /^}$/);
          rust['Field recipe'] = excerpt('crates/style/src/field.rs');
          ref.Input = tsx('ui/input');
          ref.Label = tsx('ui/label');
          if (id === 'form') ref.Field = tsx('ui/field');
        }
        if (id === 'rtl') {
          rust['Language selection'] = fn(rtl, 'localized');
          ref['Language selector'] = tsx('language-selector');
        }
      }
      if (component === 'pagination') {
        if (id === 'demo' || id === 'rtl') rust.Navigation = fn(module, 'navigation');
        if (id === 'rtl') {
          rust['English example'] = fn(module, 'demo');
          rust['Language selection'] = fn(rtl, 'localized_with_query');
        }
        if (id === 'icons-only' || id === 'rtl') {
          rust['Page sizes'] = excerpt(module, /^const SIZES/, /^const DEFAULT_SIZE/);
          rust['Selection on language change'] = excerpt(module, /^fn page_size_index/, /^fn rtl\(/, -2);
          rust['Shared state'] = fn(module, 'examples');
        }
        if (id === 'icons-only') {
          rust['Page size field'] = excerpt('crates/core/src/components/pagination/page_size.rs', /^\/\/!/, /^#\[cfg\(test\)\]/, -2);
          rust['Field layout'] = excerpt('crates/core/src/components/field.rs', /^impl LowerToTree for Field /, /^}$/);
          rust['Field recipe'] = excerpt('crates/style/src/field.rs');
          rust['Label association'] = fn('crates/core/src/components/label.rs', 'associated_control');
          Object.assign(rust, select());
          ref.Field = tsx('ui/field');
          ref.Select = tsx('ui/select');
        }
        rust['Pagination parts'] = excerpt('crates/core/src/components/pagination/links.rs', /^\/\/!/, /^#\[cfg\(test\)\]/, -2);
        rust['Headless links'] = excerpt('crates/core/src/headless/pagination.rs', /^\/\/\/ Intent of an authored/, /^#\[cfg\(test\)\]/, -2);
        rust['Pagination recipe'] = excerpt('crates/style/src/pagination.rs');
        if (id !== 'simple') {
          rust['DOM icon direction'] = fn('crates/web/src/render/icon.rs', 'install_directional_icon_style');
          rust['Graphics icon direction'] = fn('crates/graphics/src/walker/icon.rs', 'render_icon');
          rust['Graphics vector layers'] = fn('crates/graphics/src/walker/icon.rs', 'build_layers');
        }
        rust['Canvas link clipping'] = excerpt('crates/web/src/canvas/link_clip.rs', /^\/\/!/, /^#\[cfg\(test\)\]/, -2);
        rust['Button colors'] = fn('crates/style/src/button.rs', 'colors');
        rust['Button sizing'] = excerpt('crates/style/src/button.rs', /^pub struct ButtonMetrics/, /^pub fn sized/, -2);
        rust['Link semantics'] = fn('crates/core/src/components/view_input.rs', 'link_view');
        rust['Native canvas links'] = excerpt('crates/web/src/canvas_links.rs');
        ref.Button = tsx('ui/button-rtl');
        ref['Reference frame'] = tsx('pagination-examples');
      }
      if (component === 'navigation-menu') {
        rust['Shared menu'] = fn(module, 'menu');
        rust['English labels'] = excerpt(module, /^const ENGLISH/, /^};/);
        rust['Status icons'] = excerpt(module, /^const DASHED/, /^const DASHED/);
        rust['Check and alert icons'] = excerpt(fixture + 'src/viewer_icons.rs', /^pub\(super\) const CHECK/, /^pub\(super\) const ERROR/);
        rust['Icon document'] = fn(fixture + 'src/viewer_icons.rs','document');
        if (id === 'rtl') {
          rust['Translations'] = excerpt(module, /^const ARABIC/, /^fn menu\(/,-2);
          rust['Language selection'] = fn(rtl,'localized_with_query');
        }
        rust['Navigation parts'] = excerpt('crates/core/src/components/navigation_menu.rs');
        rust['Navigation input'] = excerpt('crates/core/src/components/navigation_menu/input.rs', /^\/\/!/, /^#\[cfg\(test\)\]/,-2);
        rust['Headless navigation'] = excerpt('crates/core/src/headless/navigation_menu.rs', /^\/\/!/, /^#\[cfg\(test\)\]/,-2);
        rust['Navigation recipe'] = excerpt('crates/style/src/navigation_menu.rs');
        rust['Placement'] = fn('crates/core/src/components/overlay/anchor.rs', 'place');
        rust['Hover and focus'] = fn('crates/core/src/components/overlay/hover.rs', 'update_preview');
        rust['Open panel'] = fn('crates/core/src/components/overlay.rs', 'open_control');
        rust['Indicator visibility'] = fn('crates/core/src/components/overlay.rs', 'set_panel_visible');
        rust['Preview timing'] = excerpt('crates/core/src/headless/preview.rs', /^\/\/!/, /^#\[cfg\(test\)\]/,-2);
        rust['DOM preview'] = excerpt('crates/web/src/render/overlay.rs', /^    fn wire_hover\(/, /^    fn update_hover\(/,-2);
        rust['DOM focus'] = excerpt('crates/web/src/render/overlay.rs', /^    fn guard_focus\(/, /^    }/);
        rust['Canvas navigation'] = excerpt('crates/web/src/canvas_links.rs');
        rust['Canvas preview'] = excerpt('crates/web/src/canvas/overlay.rs', /^    fn refresh_timed_anchors\(/, /^    }/);
        rust['Canvas touch scroll'] = excerpt('crates/web/src/canvas/overlay.rs', /fn begin_overlay_gesture\(/, /fn escape_overlay\(/,-2);
        rust['Canvas Tab'] = excerpt('crates/web/src/canvas/overlay.rs', /fn close_overlay_on_tab\(/, /^    }/);
        rust['Canvas Escape'] = excerpt('crates/web/src/canvas/overlay.rs', /fn escape_overlay\(/, /^    }/);
        ref['Reference frame'] = tsx('navigation-menu-examples');
      }
      if (component === 'native-select') {
        if (['demo', 'rtl'].includes(id)) {
          rust['Status options'] = excerpt(module, /^const STATUS_VALUES/, /^}$/);
        }
        if (['disabled', 'invalid'].includes(id)) rust['Fruit options'] = fn(module, 'fruits');
        if (id === 'rtl') {
          rust['Locale state'] = excerpt(module, /^fn status_index/, /^fn rtl\(/, -2);
          rust['Language changes'] = excerpt(rtl, /^fn language_index/, /^pub\(super\) fn localized_with_query/,-2);
          rust['Language selection'] = fn(rtl, 'localized_with_query');
          rust['English example'] = fn(module, 'demo');
        }
        rust['Field appearance'] = excerpt('crates/style/src/element.rs', /^pub struct ChoiceField /, /^}$/);
        rust['WebGPU measurement'] = excerpt('crates/graphics/src/walker.rs', /^    fn measure_custom_leaf\(/, /^    }$/);
        rust['WebGPU placement'] = excerpt('crates/graphics/src/bridge.rs', /^    impl WgpuRenderable for SelectRenderer /, /^    }$/);
        rust['WebGPU pointer'] = fn('crates/graphics/src/pointer.rs', 'select_target');
        rust['Option scrolling'] = excerpt('crates/graphics/src/pointer.rs', /^pub struct ChoiceScroll /, /^fn select_target/, -2);
        rust['Touch selection'] = excerpt('crates/web/src/canvas/overlay.rs', /^    pub\(super\) fn begin_overlay_gesture/, /^    pub\(super\) fn escape_overlay/, -2);
        rust['Focus changes'] = fn('crates/web/src/canvas.rs', 'set_focused_node');
        rust['WebGPU keyboard'] = fn('crates/web/src/canvas.rs', 'apply_focused_custom_control_key');
        rust['Select API and parts'] = excerpt('crates/core/src/components/select.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Headless selection'] = excerpt('crates/core/src/headless/select.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Select recipe'] = excerpt('crates/style/src/native_select.rs');
        rust['DOM native select'] = fn('crates/web/src/render.rs', 'render_select');
        rust['DOM styles'] = excerpt('crates/web/styles.css', /^  :where\(\[data-slot="native-select-wrapper"\]\)/, /^  :where\(\.combobox\)/, -2);
        rust['WebGPU select'] = excerpt('crates/graphics/src/components/select.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        ref['Reference frame'] = tsx('native-select-examples');
      }
      if (component === 'label') {
        rust.Label = excerpt('crates/core/src/components/label.rs', /^pub struct Label /, /^#\[cfg\(test\)\]/, -2);
        rust.Checkbox = excerpt('crates/core/src/components/checkbox.rs');
        rust['Field layout'] = excerpt('crates/core/src/components/field.rs');
        rust['Label recipe'] = excerpt('crates/style/src/label.rs');
        if (id === 'field') {
          Object.assign(rust, select());
          ref.Select = tsx('ui/select');
        }
        ref.Checkbox = tsx('ui/checkbox');
        ref['Reference frame'] = tsx('label-examples');
      }
      if (component === 'item') {
        rust['Item API and parts'] = excerpt('crates/core/src/components/item.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Item recipe'] = excerpt('crates/style/src/item.rs');
        rust['DOM fallback styles'] = excerpt('crates/web/styles.css', /^  :where\(\.mikui-item-group,/, /^}$/);
        rust['DOM line limit'] = excerpt('crates/web/src/render.rs', /^            if let Some\(lines\).*::LineClamp>/, /^            }$/);
        rust['Canvas text measurement'] = excerpt('crates/graphics/src/walker.rs', /^    fn measure_text_leaf\(/, /^    }$/, 0,
          /^impl LeafMeasure for RegisteredLayoutMeasure/);
        rust['Nested controls'] = fn('crates/core/src/components/view_input.rs', 'contains_control');
        if (id === 'dropdown') rust['Menu recipe'] = excerpt('crates/style/src/dropdown_menu.rs');
        ref['Reference frame'] = tsx('item-examples');
        const glyphs = {
          demo: ['CHEVRON_RIGHT', 'BADGE_CHECK'],
          variant: ['INBOX'],
          size: ['INBOX'],
          icon: ['SHIELD_ALERT'],
          avatar: ['PLUS'],
          group: ['PLUS'],
          link: ['CHEVRON_RIGHT', 'EXTERNAL_LINK'],
          dropdown: ['CHEVRON_DOWN'],
          rtl: ['CHEVRON_RIGHT', 'BADGE_CHECK'],
        };
        for (const glyph of glyphs[id] ?? []) {
          const path = glyph === 'PLUS' ? button : glyph === 'BADGE_CHECK' ? fixture + 'src/viewer_icons.rs' : module;
          rust[glyph] = excerpt(path, new RegExp('^(?:pub.* )?const ' + glyph + ':'), /;$/);
        }
        if (glyphs[id]) {
          rust['Icon parser'] = fn(fixture + 'src/viewer_icons.rs', 'document');
          rust['SVG wrapper'] = fn(button, 'svg_source');
        }
        if (['demo', 'rtl'].includes(id)) {
          rust['Preview text'] = excerpt(module, /^struct Copy/, /^fn glyph/, -2);
        }
        if (['demo', 'avatar', 'icon', 'group', 'dropdown', 'rtl'].includes(id)) {
          rust['Button API'] = buttonParts['Button API'];
          ref.Button = tsx(id === 'rtl' ? 'ui/button-rtl' : 'ui/button');
        }
        if (['avatar', 'group', 'dropdown'].includes(id)) {
          rust['Portraits'] = excerpt(module, /^const SHADCN:/, /^const SONGS:/, -2);
          rust['Avatar API'] = excerpt('crates/core/src/components/avatar.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
          ref.Avatar = tsx('ui/avatar');
        }
        if (id === 'avatar') {
          rust['Avatar group recipe'] = excerpt('crates/style/src/avatar.rs');
        }
        if (id === 'image') {
          rust['Cover art'] = excerpt(module, /^const SONGS:/, /^\];/);
        }
        if (id === 'header') {
          rust['Model photos'] = excerpt(module, /^const MODELS:/, /^\];/);
        }
        if (['image', 'header', 'avatar', 'group', 'dropdown'].includes(id)) {
          rust['Image API'] = excerpt('crates/core/src/components/image.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        }
        if (['demo', 'image', 'link', 'rtl'].includes(id)) {
          rust['Link semantics'] = excerpt('crates/core/src/headless/link.rs');
          rust['Responsive wrapper'] = excerpt('crates/runtime/src/view_geometry.rs', /^pub struct FollowChildVisibility/, /^}$/);
          rust['DOM visibility'] = excerpt('crates/web/src/render/view_geometry.rs', /^struct LayoutFrame /, /^pub\(super\) fn project\(/, -2);
          rust['DOM hover'] = excerpt('crates/web/styles.css', /^  :where\(a\[data-mikui-hover-fill\]/, /^  }$/);
          rust['Canvas hit projection'] = fn('crates/web/src/canvas/view_input.rs', 'project_hits');
          rust['Retained link'] = fn('crates/core/src/components/view_input.rs', 'link_view');
          rust['DOM navigation'] = fn('crates/web/src/render.rs', 'set_safe_href');
          rust['Canvas navigation'] = fn('crates/web/src/canvas_links.rs', 'control_link');
        }
        if (id === 'dropdown') {
          rust['Dropdown Menu'] = excerpt('crates/core/src/components/dropdown_menu.rs');
          rust['Menu input'] = excerpt('crates/core/src/components/dropdown_menu/input.rs');
          rust['Headless menu'] = excerpt('crates/core/src/headless/menu.rs');
          ref.Menu = tsx('ui/dropdown-menu');
        }
      }
      if (component === 'hover-card') {
        rust['Trigger and delays'] = fn(module, 'hover_card');
        rust['Button helper'] = fn(button, 'button');
        rust['Hover Card API'] = excerpt('crates/core/src/components/hover_card.rs', /^use /, /^#\[cfg\(test\)\]/, -1);
        rust['Timing'] = excerpt('crates/core/src/headless/preview.rs');
        rust['Timed anchors'] = excerpt('crates/core/src/components/overlay/hover.rs');
        rust['DOM preview events'] = excerpt('crates/web/src/render/overlay.rs', /^    fn wire_hover/, /^    fn dismiss_hover/, -1);
        rust['WebGPU preview events'] = excerpt('crates/web/src/canvas/overlay.rs', /^    fn timed_target/, /^    pub\(super\) fn cancel_timed_anchors/, -1);
        rust['Placement'] = excerpt('crates/core/src/components/overlay/anchor.rs');
        rust['Hover Card recipe'] = excerpt('crates/style/src/hover_card.rs');
        ref.Button = tsx(id === 'rtl' ? 'ui/button-rtl' : 'ui/button');
        ref['Reference frame'] = tsx('hover-card-examples');
        if (id === 'demo' || id === 'basic') {
          rust.Profile = fn(module, 'profile');
        } else {
          rust['Physical and logical sides'] = excerpt(module, /^const SIDES/, /^fn sides/, -2);
          rust['Trigger layout'] = fn(module, 'trigger_row');
        }
        if (id === 'rtl') {
          rust['Language selection'] = fn(rtl, 'localized');
          rust.Products = excerpt(module, /^struct ProductCopy/, /^fn trigger_row/, -2);
          rust['Product sides'] = excerpt(module, /^fn product_sides/, /^}$/);
          ref['Language selector'] = tsx('language-selector');
        }
      }
      if (component === 'field') {
        const checkout = id === 'demo' || id === 'rtl';
        const controls = {
          input: ['input', 'fieldset', 'responsive'], textarea: ['textarea'], select: ['select'],
          checkbox: ['group', 'checkbox'], 'radio-group': ['radio', 'choice-card'],
          switch: ['switch'], slider: ['slider'], button: ['responsive'],
        };
        for (const [part, ids] of Object.entries(controls)) {
          if (!ids.includes(id) && !(checkout && ['input','select','checkbox','button','textarea'].includes(part))) continue;
          ref[part] = tsx('ui/' + part + (id === 'rtl' && part === 'button' ? '-rtl' : ''));
          const api = ({input: 'text_field', 'radio-group': id === 'choice-card' ? 'radio_cards' : 'radio_group'})[part] ?? part;
          if (part !== 'slider') rust[part] = excerpt('crates/core/src/components/' + api + '.rs');
        }
        if (checkout) {
          rust['Checkout form'] = fn(module, 'checkout');
          rust['Checkout data'] = excerpt(module, /^struct CheckoutCopy/, /^fn input_control/, -2);
        }
        if (checkout || id === 'select') {
          Object.assign(rust, select());
          delete rust.select;
          ref.select = tsx('ui/select');
        }
        for (const helper of ['input_control', 'checkbox_row', 'action_row', 'options']) {
          if ([rust.Example, rust['Checkout form']].some(key => sources[key]?.code.includes(helper + '('))) {
            rust[helper] = fn(module, helper);
          }
        }
        if (id === 'rtl') {
          rust['Language selection'] = fn(rtl, 'localized');
          ref['Language selector'] = tsx('language-selector');
        }
        if (id === 'slider') {
          rust['Range component'] = excerpt('crates/core/src/components/slider/range.rs', /^\/\/!/, /^#\[cfg\(test\)\]/, -1);
          rust['Range input'] = excerpt('crates/core/src/components/slider/parts.rs');
          rust['Range behavior'] = excerpt('crates/core/src/headless/range_slider.rs', /^\/\/!/, /^#\[cfg\(test\)\]/, -1);
          rust['Slider recipe'] = excerpt('crates/style/src/slider.rs');
        }
        if (id === 'choice-card') rust['Choice recipe'] = excerpt('crates/style/src/choice.rs');
        if (id === 'switch') rust['Generated values'] = excerpt('crates/style/src/measured/shadcn_nova/switch.rs');
        rust['Field parts'] = excerpt('crates/core/src/components/field.rs', /^/, /^#\[cfg\(test\)\]/, -1);
        rust['Field recipe'] = excerpt('crates/style/src/field.rs');
        rust['DOM associations'] = fn('crates/web/src/render.rs', 'apply_field_part');
        rust['DOM field styles'] = excerpt('crates/web/styles.css', /^  :where\(\[data-slot="field-set"/, /^  :where\(\.mikui-menubar/, -2);
        ref['Reference frame'] = tsx('field-examples');
      }
      if (component === 'empty') {
        rust['Empty API and parts'] = excerpt('crates/core/src/components/empty.rs', /^use /, /^#\[cfg\(test\)\]/, -1);
        rust['Empty recipe'] = excerpt('crates/style/src/empty.rs');
        rust['Paint and borders'] = excerpt('crates/style/src/element.rs');
        ref['Reference frame'] = tsx('empty-examples');
        if (id !== 'input-group') {
          rust['Button defaults'] = fn(button, 'button');
          ref.Button = tsx(id === 'rtl' ? 'ui/button-rtl' : 'ui/button');
        }
        if (id === 'demo' || id === 'rtl') {
          rust.Translations = excerpt(module, /^struct ProjectsCopy/, /^fn icon/, -1);
        }
        if (id === 'avatar' || id === 'avatar-group') {
          rust.Assets = excerpt(module, /^const SHADCN/, /^struct ProjectsCopy/, -1);
          rust.Avatar = excerpt('crates/core/src/components/avatar.rs', /^use /, /^#\[cfg\(test\)\]/, -1);
          ref.Avatar = tsx('ui/avatar');
        }
        if (id !== 'avatar') {
          rust['Icon paths'] = excerpt(fixture + 'src/viewer_empty_icons.rs');
          rust['Shared paths'] = excerpt(fixture + 'src/viewer_icons.rs');
          rust['SVG wrapper'] = fn(button,'svg_source');
          if (!['input-group','outline'].includes(id)) rust['Icon button'] = fn(button,'with_icon');
          if (id === 'avatar-group') rust.Plus = excerpt(button, /^pub.*const PLUS:/, /^pub.*const PLUS:/);
        }
        if (id === 'outline') rust['WebGPU outline'] = excerpt('crates/graphics/src/walker/dashed_border.rs');
        if (id === 'input-group') {
          rust['Input Group'] = excerpt('crates/core/src/components/input_group.rs');
          rust.Kbd = excerpt('crates/core/src/components/kbd.rs');
          rust['DOM add-on spacing'] = excerpt('crates/web/styles.css', /^  :where\(\.input-group-row > \.input-group-addon-icon\)/, /^  :where\(\.input-group-row > p:first-child/, -1);
          rust['Editor and add-on measurement'] = excerpt('crates/layout/src/flex/input_group.rs');
          ref.InputGroup = tsx('ui/input-group');
          ref.Kbd = tsx('ui/kbd');
        }
      }
      if (component === 'drawer') {
        rust.Trigger = fn(module, 'button');
        rust['Drawer API'] = excerpt('crates/core/src/components/drawer.rs');
        rust['Headless gestures'] = excerpt('crates/core/src/headless/surface.rs');
        rust['Overlay behavior'] = excerpt('crates/core/src/components/overlay.rs');
        rust['Drawer recipe'] = excerpt('crates/style/src/drawer.rs');
        rust['Button recipe'] = excerpt('crates/style/src/button.rs');
        rust['DOM theme selection'] = excerpt(fixture + 'src/lib.rs', /^    pub fn start\(\) -> Result/, /^            let app = mikui_web::Mikui::new/);
        rust['Accent tokens'] = excerpt('crates/web/styles.css', /^  :where\(\[data-mikui-accent/, /^  :where\(\.kbd,/, -2);
        rust['WebGPU accent'] = excerpt('crates/graphics/src/theme.rs', /^    pub fn with_blue_accent/, /^    }/);
        rust['DOM overlay'] = excerpt('crates/web/src/render/overlay.rs');
        rust['WebGPU overlay'] = excerpt('crates/graphics/src/walker/fixed_layers.rs');
        rust['Canvas input'] = excerpt('crates/web/src/canvas/overlay.rs');
        ref.Theme = excerpt(reference + 'rhea-blue.css');
        if (id === 'demo') {
          rust['Radio cards'] = excerpt('crates/core/src/components/radio_cards.rs');
          rust['Selection model'] = excerpt('crates/core/src/headless/radio_group.rs');
          rust['Option recipe'] = excerpt('crates/style/src/choice.rs');
          rust['Control routing'] = excerpt('crates/core/src/components/view_input.rs');
          rust.Notification = excerpt(fixture + 'src/viewer_toast.rs');
          ref.Options = tsx('ui/rhea/radio-group');
          ref.Field = tsx('ui/rhea/field');
          ref.Badge = tsx('ui/rhea/badge');
        }
        if (id === 'demo' || id === 'nested') ref['Mobile breakpoint'] = excerpt(reference + 'use-mobile.ts');
        if (id === 'dialog') {
          rust.Field = excerpt('crates/core/src/components/field.rs', /^impl Field /, /^}$/);
          rust.Input = excerpt('crates/core/src/components/text_field.rs', /^impl TextField /, /^}$/);
          ref.Dialog = tsx('ui/rhea/dialog');
          ref.Input = tsx('ui/rhea/input');
          ref.Label = tsx('ui/rhea/label');
          ref['Desktop breakpoint'] = tsx('use-media-query');
        }
        ref.Button = tsx('ui/rhea/button');
      }
      if (component === 'dialog') {
        rust['Dialog API'] = excerpt('crates/core/src/components/dialog.rs');
        ref.Button = tsx('ui/button');
      }
      if (component === 'date-picker') {
        rust['Picker bindings'] = excerpt(module, /^mod host /);
        rust['Date Picker API'] = excerpt('crates/web/src/date_picker.rs');
        rust['Calendar API'] = excerpt('crates/core/src/components/calendar.rs');
        ref.Popover = tsx('ui/popover');
      }
      if (component === 'calendar') {
        rust['Calendar API'] = excerpt('crates/core/src/components/calendar.rs', /^impl Calendar /, /^}$/);
        rust['Calendar navigation'] = fn('crates/core/src/components/calendar.rs', 'navigate');
        ref.Button = tsx('ui/button');
      }
      if (component === 'carousel') {
        rust['Carousel API'] = excerpt('crates/core/src/components/carousel.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['View events'] = excerpt('crates/core/src/components/view_input.rs');
        rust['Headless navigation'] = excerpt('crates/core/src/headless/carousel.rs');
        rust['Carousel recipe'] = excerpt('crates/style/src/carousel.rs');
        rust['DOM projection'] = excerpt('crates/web/src/render/view_input.rs');
        rust['Canvas input'] = excerpt('crates/web/src/canvas/view_input.rs');
        rust['WebGPU layout'] = excerpt('crates/layout/src/flex_view_geometry.rs');
        ref.Card = tsx('ui/card');
        ref.Button = tsx('ui/button');
      }
      if (component === 'card') {
        rust['Card API'] = excerpt('crates/core/src/components/card.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        if (['demo', 'spacing', 'rtl'].includes(id)) {
          rust['Login content'] = excerpt(module, /^struct Copy/, /^};/);
          ref.Input = tsx('ui/input');
        }
        if (id === 'image') {
          rust['Theme selection'] = fn(fixture + 'src/viewer_aspect_ratio.rs', 'dark_theme');
          rust['Image conversion'] = excerpt('crates/core/src/components/image.rs', /^    pub fn from_monochrome/, /^    }/);
          ref.Badge = tsx('ui/badge');
        }
        ref.Button = tsx('ui/button');
      }
      if (component === 'breadcrumb') {
        rust['Breadcrumb list'] = excerpt('crates/core/src/components/breadcrumb.rs', /^impl BreadcrumbList /, /^}$/);
        rust['Icon paths'] = excerpt(module, /^const MORE:/, /^const DOWN:/);
        if (['demo', 'dropdown', 'rtl'].includes(id)) {
          rust['Menu items'] = fn(module, 'menu');
          rust['DOM menus'] = fn(module, 'mount_menus');
          rust['WebGPU menus'] = fn(module, 'canvas_menus');
          ref.Menu = tsx('ui/dropdown-menu');
        }
        rust['DOM links'] = buttonParts['DOM renderer'];
        rust['WebGPU links'] = buttonParts['WebGPU renderer'];
      }
      if (component === 'badge') {
        Object.assign(rust, recipe);
        rust['Badge painting'] = excerpt('crates/graphics/src/components/badge_nova.rs');
        rust['Badge recipe'] = excerpt('crates/style/src/badge.rs');
        rust['Badge API'] = excerpt('crates/core/src/components/badge.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['DOM renderer'] = fn('crates/web/src/render.rs', 'render_badge');
        rust['WebGPU renderer'] = excerpt('crates/graphics/src/components/badge.rs');
        rust['Icon paths'] = excerpt(fixture + 'src/viewer_icons.rs');
        if (id === 'spinner') ref.Spinner = tsx('ui/spinner');
      }
      if (component === 'bubble') {
        rust['Bubble API'] = excerpt('crates/core/src/components/conversation.rs', /^impl Bubble /, /^}$/);
        rust['WebGPU rendering'] = fn('crates/graphics/src/walker/conversation.rs', 'bubble_chrome');
        if (['reactions', 'link-button'].includes(id)) rust['Notifications'] = excerpt(fixture + 'src/viewer_toast.rs');
        if (['popover', 'tooltip', 'collapsible'].includes(id)) ref[id] = tsx('ui/rhea/' + id);
        ref.Button = tsx('ui/rhea/button');
        ref.Theme = excerpt(reference + 'rhea-blue.css');
      }
      if (component === 'attachment') {
        rust['Attachment API'] = excerpt('crates/core/src/components/conversation.rs', /^impl Attachment /, /^}$/);
        if (id === 'trigger') {
          rust['DOM preview'] = fn(module, 'mount_preview');
          rust['Canvas preview'] = fn(module, 'mount_canvas_preview');
          rust['Preview dialog'] = fn(module, 'preview_dialog');
          ref.Dialog = tsx('ui/rhea/dialog');
        }
        ref.Button = tsx('ui/rhea/button');
        ref.Spinner = tsx('ui/rhea/spinner');
        ref.Theme = excerpt(reference + 'rhea-blue.css');
      }
      if (component === 'aspect-ratio') {
        rust.Photo = fn(module, 'photo');
        rust['Image conversion'] = excerpt('crates/core/src/components/image.rs', /^    pub fn from_monochrome/, /^    }/);
        rust['Aspect Ratio API'] = excerpt('crates/core/src/components/aspect_ratio.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Image API'] = excerpt('crates/core/src/components/image.rs', /^impl Image /, /^}$/);
        rust['DOM image'] = fn('crates/web/src/render.rs', 'render_image');
        rust['WebGPU image'] = fn('crates/graphics/src/walker.rs', 'render_image');
      }
      if (component === 'accordion') {
        rust['Accordion items'] = fn(module, 'questions');
        rust['Accordion recipe'] = excerpt('crates/style/src/accordion.rs');
        rust['Headless behavior'] = excerpt('crates/core/src/headless/accordion.rs');
        rust['Accordion API'] = excerpt('crates/core/src/components/accordion.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
        rust['Toggle behavior'] = fn('crates/core/src/components/disclosure.rs', 'toggle_disclosure');
        rust['DOM trigger'] = fn('crates/web/src/render.rs', 'render_disclosure_trigger');
        rust['DOM styles'] = excerpt('crates/web/styles.css', /^  :where\(\[data-slot="accordion"\]/, /^}/, -1);
        rust['WebGPU renderer'] = excerpt('crates/graphics/src/components/accordion.rs');
        if (id === 'card') {
          rust.Card = excerpt('crates/core/src/components/card.rs', /^impl Card /, /^}$/);
          ref.Card = tsx('ui/card');
        }
      }
      if (id === 'rtl') {
        // A whole file has its own picker and direction.
        if (!whole) {
          rust['Language selector'] = fn(rtl, 'selector');
          const queried = /\blocalized_with_query\(/.test(sources[rust.Example].code);
          rust['Language direction'] = fn(rtl, queried ? 'localized_with_query' : 'localized');
        }
        rust['WebGPU fonts'] = fn(rtl, 'configure_bidi_labels');
        ref['Language selector'] = tsx('language-selector');
      }
      // Include the actual local helpers used by each example, transitively.
      const helpers = [...read(module).matchAll(/^(?:pub[^ ]* )?fn (\w+)\(/gm)].map(m => m[1]);
      // A file example needs no helper from the component's module.
      const pending = whole ? [] : [rust.Example];
      for (const source of pending) {
        for (const helper of helpers) {
          // A builder method can share its name with a different example.
          if (!new RegExp('(?<!\\.)\\b' + helper + '\\(').test(sources[source].code)) continue;
          const part = fn(module, helper);
          if (!pending.includes(part)) pending.push(part);
          if (!Object.values(rust).includes(part)) rust[helper] = part;
        }
      }
      rust['Row layout'] = excerpt(fixture + 'src/viewer_rows.rs', /^use /, /^#\[cfg\(test\)\]/, -2);
      ref['Reference layout'] = excerpt(reference + 'reference.css');
      examples[key] = { rust: { ...rust, ...layout }, ref };
    }
  }

  const scene = fixture + 'src/viewer.rs';
  const markup = {
    card: 'card', 'scroll-area': 'scroll', badge: 'badge-row',
    slider: 'slider-row', switch: 'toggle-row', 'toggle-group': 'toggle-group-row',
  };
  for (const [, id] of read(scene).matchAll(/^        "([\w-]+)" => root\.child\(/gm)) {
    const call = excerpt(scene, new RegExp(`^        "${id}" =>`), /^        (?:".*)?\),$/);
    const rust = { Example: call };
    const code = sources[call].code;
    const local = code.match(/super::(\w+)\(/);
    const recipe = code.match(/recipes::(?:(\w+)::)?(\w+)\(/);
    if (local) rust[local[1]] = fn(fixture + 'src/lib.rs', local[1]);
    if (recipe) {
      const file = recipe[1] ?? id.replaceAll('-', '_');
      rust[recipe[2]] = fn(shared + file + '.rs', recipe[2]);
    }
    if (id === 'direction') rust.Order = fn(shared + 'direction.rs', 'order');
    if (id === 'chart') rust.Charts = fn(shared + 'chart.rs', 'recipes');
    if (id === 'typography') rust.Blocks = fn(shared + 'typography.rs', 'examples');
    if (local) rust['Capture class filtering'] = fn(fixture + 'src/lib.rs', 'harness_class');
    const ref = {};
    if (['select', 'table'].includes(id)) {
      ref.Example = tsx('examples/' + id + '-preview');
      ref.Component = tsx('ui/' + id);
    } else if (id === 'checkbox') {
      ref.Example = excerpt(fixture + 'reference/checkbox-entry.tsx');
      ref.Checkbox = excerpt(fixture + 'reference/checkbox.tsx');
    } else if (markup[id]) {
      ref['Pinned HTML'] = excerpt(fixture + 'shadcn.html', new RegExp(`^  <div .*class="parity-${markup[id]}[ "].*`), /^  <\/div>$/);
    }
    if (Object.keys(ref).length) {
      ref['Reference layout'] = markup[id] || id === 'checkbox'
        ? excerpt(fixture + 'shadcn.html', /^<style>/, /^<\/style>/)
        : excerpt(reference + 'reference.css');
    }
    examples[id] = { rust: { ...rust, ...layout }, ref };
  }
  return { sources, examples };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  writeFileSync(new URL('dist/viewer-sources.json', here), JSON.stringify(collectSources()));
}
