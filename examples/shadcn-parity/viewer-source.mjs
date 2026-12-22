function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  if (className) node.className = className;
  return node;
}

function sourceBlock(label, { path, line, code }, open) {
  const section = element('details');
  section.open = open;
  const summary = element('summary', label);
  const location = element('div', null, 'source-location');
  const end = line + code.split('\n').length - 1;
  const range = line === end ? line : line + '–' + end;
  const copy = element('button', 'Copy');
  copy.type = 'button';
  copy.setAttribute('aria-label', 'Copy ' + label);
  copy.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(code);
      copy.textContent = 'Copied';
    } catch {
      const selection = document.getSelection();
      selection.selectAllChildren(pre);
      copy.textContent = 'Selected';
    }
    setTimeout(() => { copy.textContent = 'Copy'; }, 1800);
  });
  location.append(element('span', path + ':' + range), copy);
  const pre = element('pre');
  pre.tabIndex = 0;
  // Remove only common leading indentation for display. Copy uses the
  // original bytes, including indentation. Never interpret source as HTML.
  const indent = Math.min(...code.split('\n').filter(s => s.trim()).map(s => s.search(/\S/)));
  pre.append(element('code', code.split('\n').map(s => s.slice(indent)).join('\n')));
  section.append(summary, location, pre);
  return section;
}

export function codeInspector({ examples, sources }) {
  const dialog = document.querySelector('#source-dialog');
  const title = dialog.querySelector('h2');
  const columns = dialog.querySelector('.source-columns');
  dialog.addEventListener('click', event => {
    if (event.target === dialog) dialog.close();
  });
  function show(key, name) {
    title.textContent = name;
    const { rust, ref } = examples[key];
    const note = dialog.querySelector('header p');
    note.textContent = key.startsWith('button/')
      ? 'DOM and WebGPU share this Rust example. Explicit sizes and icons use Mik/ui’s sized Button styles.'
      : 'Source from this build. Expand a section to inspect its implementation.';
    columns.replaceChildren();
    const reference = ref['Pinned HTML'] ? 'shadcn/ui · Pinned HTML' : ref.Example ? 'shadcn/ui · TSX' : 'shadcn/ui';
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
    if (!Object.hasOwn(examples, key)) return null;
    const button = element('button', 'Code', 'show-source');
    button.type = 'button';
    button.dataset.source = key;
    button.setAttribute('aria-label', 'View code for ' + name);
    button.setAttribute('aria-haspopup', 'dialog');
    button.addEventListener('click', () => show(key, name));
    return button;
  };
}
