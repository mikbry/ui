// What each component is for and what each example shows, from the texts that
// generate-viewer-examples.mjs takes from the upstream pages. Imported by Node,
// so nothing here touches the DOM when loaded.

const docsUrl = 'https://ui.shadcn.com/docs/components/base/';

// An http(s) address for a link found on the page at `base`, or null.
export function linkUrl(href, base) {
  try {
    const url = new URL(href, base);
    return url.protocol === 'https:' || url.protocol === 'http:' ? url.href : null;
  } catch {
    return null;
  }
}

const inlinePattern = /(`+)(?!`)([\s\S]*?[^`])\1(?!`)|\*\*((?:`[^`]*`|[^`*])+?)\*\*|\[((?:`[^`]*`|[^`\[\]])+)\]\(((?:[^()\s]|\([^()\s]*\))+)\)/g;

function parseInline(text) {
  const nodes = [];
  let end = 0;
  for (const match of text.matchAll(inlinePattern)) {
    if (match.index > end) nodes.push({ type: 'text', value: text.slice(end, match.index) });
    const [all, , code, strong, label, href] = match;
    if (code !== undefined) nodes.push({ type: 'code', value: /^ .*\S.* $/.test(code) ? code.slice(1, -1) : code });
    else if (strong !== undefined) nodes.push({ type: 'strong', children: parseInline(strong) });
    else nodes.push({ type: 'link', href, children: parseInline(label) });
    end = match.index + all.length;
  }
  if (end < text.length) nodes.push({ type: 'text', value: text.slice(end) });
  return nodes;
}

// The stored subset as plain data: paragraphs and one-level lists.
export function parseText(text) {
  const blocks = [];
  for (const paragraph of text.split('\n\n')) {
    let list;
    for (const line of paragraph.split('\n')) {
      const item = line.match(/^(?:-|(\d+)\.) (.*)$/);
      if (!item) {
        list = undefined;
        blocks.push({ type: 'p', children: parseInline(line) });
        continue;
      }
      const type = item[1] ? 'ol' : 'ul';
      if (list?.type !== type) blocks.push(list = { type, ...(item[1] && { start: Number(item[1]) }), items: [] });
      list.items.push(parseInline(item[2]));
    }
  }
  return blocks;
}

// The upstream example name of each row: the file its reference is built from.
// A page can embed one example twice, so the n-th row with a name gets the n-th
// entry with that name. Only the component's own page is searched.
export function rowTexts(component, rows, { examples, sources }, { components }) {
  const seen = new Map();
  return rows.map(({ id }) => {
    const path = sources[examples[component + '/' + id]?.ref.Example]?.path;
    const name = path?.split('/').pop().replace(/\.tsx$/, '');
    const nth = seen.get(name) ?? 0;
    seen.set(name, nth + 1);
    const found = components[component]?.examples.filter(example => example.name === name)[nth];
    if (!found) throw Error(`No upstream example for ${component}/${id} (${name})`);
    return found.text;
  });
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function inlineNodes(nodes, base) {
  return nodes.map(node => {
    if (node.type === 'text') return document.createTextNode(node.value);
    if (node.type === 'code') return element('code', '', node.value);
    const url = node.type === 'link' ? linkUrl(node.href, base) : null;
    const target = element(url ? 'a' : node.type === 'strong' ? 'strong' : 'span');
    if (url) Object.assign(target, { href: url, target: '_blank', rel: 'noopener' });
    target.append(...inlineNodes(node.children, base));
    return target;
  });
}

// DOM nodes for a text of the component's page; relative links and anchors
// resolve against that page.
export function textNodes(text, component) {
  const base = docsUrl + component;
  return parseText(text).map(block => {
    const node = element(block.type);
    if (!block.items) node.append(...inlineNodes(block.children, base));
    else {
      if (block.start > 1) node.start = block.start;
      for (const item of block.items) {
        const entry = element('li');
        entry.append(...inlineNodes(item, base));
        node.append(entry);
      }
    }
    return node;
  });
}

export function describe(target, component, texts) {
  target.replaceChildren(...textNodes(texts.components[component].description, component));
}

let panels = 0;

// One example row: the title line with its actions, and below it the text. A
// row without a text has nothing else.
export function rowHeading({ row, component, text, name, actions }) {
  const wrapper = element('div', 'row-heading');
  wrapper.style.setProperty('--row-height', `${row.height}px`);
  const heading = element('h4', 'titled');
  heading.dataset.example = row.id;
  const group = element('span', 'actions');
  group.append(...actions);
  heading.append(element('span', 'title', row.label), group);
  wrapper.append(heading);
  if (!text) return wrapper;

  const body = element('div', 'row-text');
  body.append(...textNodes(text, component));
  const more = element('button', 'text-more', 'More');
  more.type = 'button';
  more.hidden = true;
  more.setAttribute('aria-label', 'More about ' + name);
  const panel = element('div', 'text-panel');
  panel.id = `text-panel-${++panels}`;
  panel.popover = 'auto';
  // Reachable with Tab, so that the keyboard can scroll a long text.
  panel.tabIndex = 0;
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', name);
  panel.append(element('p', 'text-panel-title', name), ...textNodes(text, component));
  more.popoverTargetElement = panel;
  more.setAttribute('aria-controls', panel.id);
  more.setAttribute('aria-expanded', 'false');
  // Before the panel shows, at once; after it, with its size known.
  panel.addEventListener('beforetoggle', event => {
    more.setAttribute('aria-expanded', String(event.newState === 'open'));
    if (event.newState === 'open') place(panel, wrapper);
  });
  panel.addEventListener('toggle', event => {
    if (event.newState === 'open') place(panel, wrapper);
  });
  wrapper.append(body, more, panel);
  return wrapper;
}

// Beside the row, and inside the window.
function place(panel, row) {
  const box = row.getBoundingClientRect();
  const { clientWidth, clientHeight } = document.documentElement;
  const { width, height } = panel.getBoundingClientRect();
  panel.style.left = Math.max(8, Math.min(box.right + 4, clientWidth - width - 8)) + 'px';
  panel.style.top = Math.max(8, Math.min(box.top, clientHeight - height - 8)) + 'px';
}

// Cuts each text at whole lines to what its row holds, and offers the panel
// only then. Links in the part cut off leave the Tab order.
export function fitRows(container) {
  for (const row of container.querySelectorAll('.row-heading')) {
    const body = row.querySelector('.row-text');
    if (!body) continue;
    const more = row.querySelector('.text-more');
    const links = body.querySelectorAll('a');
    body.classList.remove('cut');
    body.style.removeProperty('-webkit-line-clamp');
    for (const link of links) link.removeAttribute('tabindex');
    more.hidden = true;
    // The row keeps its padding free above the line below it.
    const space = parseFloat(getComputedStyle(row).paddingBottom);
    const bottom = () => row.getBoundingClientRect().bottom - space;
    if (body.getBoundingClientRect().bottom <= bottom() + 0.5) continue;
    more.hidden = false;
    body.classList.add('cut');
    const fits = () => more.getBoundingClientRect().bottom <= bottom() + 0.5;
    const line = parseFloat(getComputedStyle(body).lineHeight);
    let lines = Math.max(1, Math.floor((bottom() - body.getBoundingClientRect().top - more.offsetHeight) / line));
    body.style.setProperty('-webkit-line-clamp', lines);
    while (lines > 1 && !fits()) body.style.setProperty('-webkit-line-clamp', --lines);
    const end = body.getBoundingClientRect().bottom;
    for (const link of links) {
      if ([...link.getClientRects()].some(rect => rect.bottom > end + 1)) link.tabIndex = -1;
    }
  }
}

// Fits again whenever widths or fonts change, and keeps an open panel beside
// its row. Returns the fit, to run after new rows are in place.
export function installRowTexts(container) {
  const fit = () => fitRows(container);
  new ResizeObserver(fit).observe(container);
  document.fonts.ready.then(fit);
  document.fonts.addEventListener('loadingdone', fit);
  const open = () => container.querySelector('.text-panel:popover-open');
  // A click in a pane does not reach this document: the window loses focus.
  window.addEventListener('blur', () => open()?.hidePopover());
  const follow = event => {
    const panel = open();
    if (panel && !panel.contains(event.target)) place(panel, panel.closest('.row-heading'));
  };
  document.addEventListener('scroll', follow, true);
  window.addEventListener('resize', follow);
  return fit;
}
