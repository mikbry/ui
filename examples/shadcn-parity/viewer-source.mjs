import { icon } from './viewer-controls.mjs';

// A documented component has no entry of its own: join what its rows share,
// leaving out each row's example.
export function componentExample(examples, component, rows) {
  const entry = { rust: {}, ref: {} };
  for (const { id } of rows) {
    for (const [side, parts] of Object.entries(entry)) {
      for (const [label, source] of Object.entries(examples[component + '/' + id]?.[side] ?? {})) {
        if (label !== 'Example' && !Object.hasOwn(parts, label)) parts[label] = source;
      }
    }
  }
  return entry;
}

function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  if (className) node.className = className;
  return node;
}

/** Copies `text`; without a clipboard, selects `shown` instead. */
export function copyButton(label, text, shown) {
  const copy = element('button', 'Copy');
  copy.type = 'button';
  copy.setAttribute('aria-label', 'Copy ' + label);
  copy.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(text);
      copy.textContent = 'Copied';
    } catch {
      const selection = document.getSelection();
      selection.selectAllChildren(shown);
      copy.textContent = 'Selected';
    }
    setTimeout(() => { copy.textContent = 'Copy'; }, 1800);
  });
  return copy;
}

function sourceBlock(label, { path, line, code }, open) {
  const section = element('details');
  section.open = open;
  const summary = element('summary', label);
  const location = element('div', null, 'source-location');
  const end = line + code.split('\n').length - 1;
  const range = line === end ? line : line + '–' + end;
  const pre = element('pre');
  location.append(element('span', path + ':' + range), copyButton(label, code, pre));
  pre.tabIndex = 0;
  // Remove only common leading indentation for display. Copy uses the
  // original bytes, including indentation. Never interpret source as HTML.
  const indent = Math.min(...code.split('\n').filter(s => s.trim()).map(s => s.search(/\S/)));
  pre.append(element('code', code.split('\n').map(s => s.slice(indent)).join('\n')));
  section.append(summary, location, pre);
  return section;
}

export function codeInspector({ examples, sources }, sections = {}) {
  const entries = { ...examples };
  for (const [component, rows] of Object.entries(sections)) {
    entries[component] ??= componentExample(examples, component, rows);
  }
  const dialog = document.querySelector('#source-dialog');
  const title = dialog.querySelector('h2');
  const columns = dialog.querySelector('.source-columns');
  dialog.addEventListener('click', event => {
    if (event.target === dialog) dialog.close();
  });
  function show(key, name) {
    title.textContent = name;
    const { rust, ref } = entries[key];
    const note = dialog.querySelector('header p');
    note.textContent = key.startsWith('button/')
      ? 'DOM and WebGPU share this Rust example. Explicit sizes and icons use Mik/ui’s sized Button styles.'
      : 'Source from this build. Expand a section to inspect its implementation.';
    columns.replaceChildren();
    const reference = ref['Pinned HTML'] ? 'shadcn/ui · Pinned HTML' : ref.Example || ref.Component ? 'shadcn/ui · TSX' : 'shadcn/ui';
    for (const [heading, parts] of [['Mik/ui · Rust', rust], [reference, ref]]) {
      const panel = element('section');
      panel.append(element('h3', heading));
      if (!Object.keys(parts).length) {
        panel.append(element('p', 'No local shadcn/ui example is mounted for this component.'));
      }
      for (const [i, [label, source]] of Object.entries(parts).entries()) {
        const open = i === 0 || (parts === rust && i === 1 && label !== 'DOM layout utilities');
        panel.append(sourceBlock(label, sources[source], open));
      }
      columns.append(panel);
    }
    dialog.showModal();
    columns.scrollTop = 0;
  }
  return (key, name) => {
    if (!Object.hasOwn(entries, key)) return null;
    const button = element('button', null, 'icon-button show-source');
    button.type = 'button';
    button.dataset.source = key;
    button.setAttribute('aria-label', 'View code for ' + name);
    button.dataset.tooltip = 'View code for ' + name;
    button.append(icon('code'));
    button.setAttribute('aria-haspopup', 'dialog');
    button.addEventListener('click', () => show(key, name));
    return button;
  };
}
