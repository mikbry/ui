import { documentationLink, installTooltips, syncScroll } from './viewer-controls.mjs';
import { loadResults, resultsView, standInsData } from './viewer-results.mjs';
import { codeInspector } from './viewer-source.mjs';
import { describe, installRowTexts, rowHeading, rowTexts } from './viewer-texts.mjs';

const baseDocs = 'https://ui.shadcn.com/docs/components/base/';
export const documented = ['accordion', 'alert', 'alert-dialog', 'aspect-ratio', 'attachment', 'avatar', 'badge', 'breadcrumb', 'bubble', 'button', 'calendar', 'card', 'carousel', 'chart', 'checkbox', 'code-block', 'collapsible', 'combobox', 'command', 'context-menu', 'data-table', 'date-picker', 'dialog', 'direction', 'drawer', 'dropdown-menu', 'empty', 'field', 'hover-card', 'input', 'input-group', 'input-otp', 'item', 'kbd', 'label', 'marker', 'menubar', 'message', 'message-scroller', 'native-select', 'navigation-menu', 'pagination', 'popover', 'progress', 'questionnaire', 'radio-group', 'resizable', 'scroll-area', 'select', 'separator', 'sheet', 'sidebar', 'skeleton', 'slider', 'switch', 'spinner', 'table', 'tabs'];
export const pendingExamples = {};
const baseReferenceComponents = new Set([...documented, 'select']);
export function documentationLinks(id) {
  // The Button page also holds the Button Group examples.
  return (id === 'button' ? ['button', 'button-group'] : [id]).map(page => [
    page.split('-').map(word => word === 'otp' ? 'OTP' : word[0].toUpperCase() + word.slice(1)).join(' '),
    baseDocs + page,
  ]);
}

export function viewerState(params, ids) {
  const id = params.get('component');
  const requested = id === 'conversation' ? 'message' : id === 'button-group' ? 'button' : id;
  return {
    component: ids.includes(requested) ? requested : 'button',
    theme: params.get('theme') === 'dark' ? 'dark' : 'light',
    viewport: params.get('viewport') === 'narrow' ? 'narrow' : 'desktop',
  };
}

export function paneUrls({ component, theme }) {
  const params = new URLSearchParams({ component, theme });
  const reference = baseReferenceComponents.has(component) ? 'viewer-reference/index.html' : 'shadcn.html';
  return [`./mikui.html?${params}`, `./${reference}?${params}`, `./webgpu.html?${params}`];
}

async function fetchJson(file) {
  const response = await fetch(new URL(file, import.meta.url));
  if (!response.ok) throw new Error(`Could not load ${file} (${response.status}).`);
  return response.json();
}

function mountViewer(entries, sections, sources, texts, data, standIns) {
  const codeButton = codeInspector(sources, sections);
  const results = resultsView(data, standIns);
  const byId = new Map(entries.map(entry => [entry.id, entry]));
  const ids = [...byId.keys()];
  const stateFromLocation = () => viewerState(new URLSearchParams(location.search), ids);
  const pageUrl = next => `?${new URLSearchParams(next)}`;
  let state = stateFromLocation();

  const nav = document.querySelector('.catalogue-entries');
  const docs = document.querySelector('.documentation');
  const componentSource = document.querySelector('.component-source');
  const notices = document.querySelector('.component-notices');
  const description = document.querySelector('.component-description');
  const scrollport = document.querySelector('.comparison-scroll');
  const board = document.querySelector('.comparison-board');
  const rowHeadings = document.querySelector('.row-headings');
  const frames = Array.from(board.querySelectorAll('iframe'));

  const sizes = new Map();
  const cleanup = new Map();
  const links = [];

  syncScroll(scrollport, document.querySelector('.comparison-head'));
  installTooltips();
  const fitRows = installRowTexts(rowHeadings);

  for (const entry of entries) {
    const item = document.createElement('li');
    const link = document.createElement('a');
    link.textContent = entry.label;
    link.dataset.component = entry.id;
    links.push(link);
    item.append(link);
    nav.append(item);
  }

  function renderControls() {
    document.documentElement.classList.toggle('dark', state.theme === 'dark');
    document.documentElement.dataset.viewport = state.viewport;
    for (const name of ['theme', 'viewport']) {
      for (const control of document.querySelectorAll(`button[data-${name}]`)) {
        control.setAttribute('aria-pressed', String(control.dataset[name] === state[name]));
      }
    }
    for (const link of links) {
      const component = link.dataset.component;
      const selected = component === state.component;
      link.href = pageUrl({ ...state, component });
      if (selected) link.setAttribute('aria-current', 'page');
      else link.removeAttribute('aria-current');
      link.tabIndex = selected ? 0 : -1;
    }
  }

  function renderDetails() {
    const { component } = state;
    document.querySelector('#component-title').textContent = byId.get(component).label;
    docs.replaceChildren(...documentationLinks(component).map(documentationLink));
    const code = codeButton(component, byId.get(component).label);
    const counts = results.counts(component, (sections[component] ?? []).map(row => row.id));
    componentSource.replaceChildren(...[counts, code].filter(Boolean));
    notices.replaceChildren();
    const pending = pendingExamples[component];
    if (pending?.length) {
      const notice = document.createElement('span');
      notice.setAttribute('role', 'status');
      notice.dataset.pendingExamples = component;
      const labels = new Intl.ListFormat('en').format(pending.map(row => row.label));
      notice.textContent = `${pending.length} pinned examples are pending, including ${labels}.`;
      notices.append(notice);
    }
    describe(description, component, texts);
    const rows = sections[component] ?? [];
    const explained = rows.length ? rowTexts(component, rows, sources, texts) : [];
    rowHeadings.replaceChildren(...rows.map((row, index) => {
      const name = byId.get(component).label + ' · ' + row.label;
      return rowHeading({ row, component, text: explained[index], name, actions: [results.button(component, row.id, name), codeButton(component + '/' + row.id, name)] });
    }));
    fitRows();
  }

  function updateHeight() {
    const rows = sections[state.component];
    const height = rows ? rows.reduce((total, row) => total + row.height, 0) : Math.max(240, ...sizes.values());
    board.style.setProperty('--pane-height', `${height}px`);
  }

  function observeContent(frame) {
    const page = frame.contentDocument;
    if (!page?.documentElement) return;
    let content;
    let layout;
    let intrinsic;
    const observeRoot = () => {
      const current = page.querySelector('[data-viewer-content]');
      if (!current || current === content) return;
      content = current;
      layout?.disconnect();
      intrinsic?.disconnect();
      const resize = () => {
        const box = content.getBoundingClientRect();
        const measured = Number(content.dataset.contentHeight) || box.height;
        sizes.set(frame.id, Math.ceil(box.top + page.defaultView.scrollY + measured));
        updateHeight();
      };
      layout = new ResizeObserver(resize);
      intrinsic = new MutationObserver(resize);
      layout.observe(content);
      intrinsic.observe(content, { attributes: true, attributeFilter: ['data-content-height'] });
      resize();
    };
    const mount = new MutationObserver(observeRoot);
    mount.observe(page.documentElement, {
      subtree: true, childList: true, attributes: true, attributeFilter: ['data-viewer-content'],
    });
    cleanup.set(frame.id, () => {
      mount.disconnect();
      layout?.disconnect();
      intrinsic?.disconnect();
    });
    observeRoot();
  }

  function renderPanes() {
    const urls = paneUrls(state);
    const componentLabel = byId.get(state.component).label;
    sizes.clear();
    updateHeight();
    for (const [index, previous] of frames.entries()) {
      // A fresh frame discards the previous document immediately. Slow mounts
      // from earlier selections cannot reappear while switching components.
      cleanup.get(previous.id)?.();
      cleanup.delete(previous.id);
      const frame = document.createElement('iframe');
      frame.id = previous.id;
      frame.title = `${previous.closest('.frame-cell').dataset.renderer} · ${componentLabel}`;
      frame.dataset.loading = 'true';
      frame.addEventListener('load', () => {
        if (!frame.isConnected) return;
        delete frame.dataset.loading;
        if (!sections[state.component]) observeContent(frame);
      }, { once: true });
      frame.src = new URL(urls[index], import.meta.url);
      previous.replaceWith(frame);
      frames[index] = frame;
    }
  }

  function apply(next, mode) {
    const selectionChanged = state.component !== next.component;
    const themeChanged = state.theme !== next.theme;
    state = next;
    if (mode === 'push') history.pushState(null, '', pageUrl(state));
    if (mode === 'replace') history.replaceState(null, '', pageUrl(state));
    renderControls();
    if (selectionChanged) {
      renderDetails();
      scrollport.scrollTop = 0;
      nav.querySelector('[aria-current="page"]').scrollIntoView({ block: 'nearest' });
    }
    if (selectionChanged || themeChanged) renderPanes();
  }

  nav.addEventListener('click', event => {
    const link = event.target.closest('a[data-component]');
    if (!link || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
    event.preventDefault();
    if (state.component !== link.dataset.component) apply({ ...state, component: link.dataset.component }, 'push');
  });
  nav.addEventListener('keydown', event => {
    const index = links.indexOf(event.target);
    if (index < 0 || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const destinations = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: links.length - 1 };
    if (!Object.hasOwn(destinations, event.key)) return;
    event.preventDefault();
    const next = links[Math.min(links.length - 1, Math.max(0, destinations[event.key]))];
    for (const link of links) link.tabIndex = link === next ? 0 : -1;
    next.focus();
  });
  document.querySelector('.settings').addEventListener('click', event => {
    const { theme, viewport } = event.target.dataset;
    if (theme && state.theme !== theme) apply({ ...state, theme }, 'replace');
    if (viewport && state.viewport !== viewport) apply({ ...state, viewport }, 'replace');
  });
  window.addEventListener('popstate', () => apply(stateFromLocation()));

  renderControls();
  renderDetails();
  renderPanes();
  if (new URLSearchParams(location.search).get('component') === 'button-group') {
    rowHeadings.querySelector('[data-example="button-group"]').scrollIntoView({ block: 'center' });
  }
  nav.querySelector('[aria-current="page"]').scrollIntoView({ block: 'nearest' });
}

if (typeof document !== 'undefined') {
  try {
    const [entries, sections, sources, texts, data, standIns] = await Promise.all([
      fetchJson('./viewer-catalogue.json'),
      Promise.all(documented.map(async id => [id, await fetchJson(`./viewer-${id}-rows.json`)])).then(Object.fromEntries),
      fetchJson('./dist/viewer-sources.json'),
      fetchJson('./viewer-texts.json'),
      loadResults(),
      fetchJson('./viewer-stand-ins.json').then(standInsData),
    ]);
    mountViewer(entries, sections, sources, texts, data, standIns);
    document.documentElement.dataset.smoke = 'pass';
  } catch (error) {
    document.documentElement.dataset.smoke = 'fail';
    document.querySelector('.comparison').hidden = true;
    const message = document.querySelector('.viewer-error');
    message.textContent = error.message;
    message.hidden = false;
  }
}
