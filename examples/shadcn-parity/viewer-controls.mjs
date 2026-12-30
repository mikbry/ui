// Icon buttons, tooltips and header scrolling for the component viewer.
// Imported by Node tests, so nothing here touches the DOM when loaded.

// Lucide paths (viewer-reference/LICENSE-lucide.txt).
const icons = {
  approximately: ['M5 15a6.5 6.5 0 0 1 7 0 6.5 6.5 0 0 0 7 0', 'M5 9a6.5 6.5 0 0 1 7 0 6.5 6.5 0 0 0 7 0'],
  check: ['M20 6 9 17l-5-5'],
  code: ['m16 18 6-6-6-6', 'm8 6-6 6 6 6'],
  dash: ['M5 12h14'],
  'external-link': ['M15 3h6v6', 'M10 14 21 3', 'M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6'],
  cross: ['M18 6 6 18', 'm6 6 12 12'],
  'not-equal': ['M5 9h14', 'M5 15h14', 'M19 5 5 19'],
  swap: ['m16 3 4 4-4 4', 'M20 7H4', 'm8 21-4-4 4-4', 'M4 17h16'],
};

export function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  for (const [key, value] of Object.entries({
    viewBox: '0 0 24 24', width: 14, height: 14, fill: 'none', stroke: 'currentColor',
    'stroke-width': 2, 'stroke-linecap': 'round', 'stroke-linejoin': 'round',
    'aria-hidden': 'true', focusable: 'false',
  })) svg.setAttribute(key, value);
  for (const d of icons[name]) {
    const path = document.createElementNS(svg.namespaceURI, 'path');
    path.setAttribute('d', d);
    svg.append(path);
  }
  return svg;
}

export function documentationLink([label, url]) {
  const link = document.createElement('a');
  const name = `shadcn/ui documentation for ${label} (opens in a new tab)`;
  link.className = 'icon-button documentation-link';
  link.href = url;
  link.target = '_blank';
  link.rel = 'noopener';
  link.setAttribute('aria-label', name);
  link.dataset.tooltip = name;
  link.append(icon('external-link'));
  return link;
}

// The column titles sit outside the scrolling panes. Either side can scroll:
// focusing an off-screen link scrolls the titles on their own.
export function syncScroll(first, second) {
  for (const [from, to] of [[first, second], [second, first]]) {
    from.addEventListener('scroll', () => {
      if (to.scrollLeft !== from.scrollLeft) to.scrollLeft = from.scrollLeft;
    }, { passive: true });
  }
}

// One tooltip for every `[data-tooltip]` element. Unlike `title` it also shows
// for keyboard focus. The element's accessible name already says the same.
export function installTooltips() {
  const tooltip = document.createElement('div');
  tooltip.className = 'tooltip';
  tooltip.setAttribute('aria-hidden', 'true');
  tooltip.hidden = true;
  document.body.append(tooltip);
  let anchor, at, timer, frame;
  const hide = () => {
    clearTimeout(timer);
    cancelAnimationFrame(frame);
    anchor = undefined;
    tooltip.hidden = true;
  };
  const place = () => {
    if (!anchor.isConnected) return hide();
    at = anchor.getBoundingClientRect();
    tooltip.textContent = anchor.dataset.tooltip;
    tooltip.hidden = false;
    // Measure at the corner, where the window edge cannot squeeze the text.
    tooltip.style.left = tooltip.style.top = '0px';
    const { width, height } = tooltip.getBoundingClientRect();
    const x = at.x + at.width / 2 - width / 2;
    const below = at.bottom + 6;
    tooltip.style.left = Math.max(4, Math.min(x, document.documentElement.clientWidth - width - 4)) + 'px';
    tooltip.style.top = (below + height > innerHeight - 4 ? at.y - height - 6 : below) + 'px';
  };
  const show = (target, wait) => {
    hide();
    anchor = target;
    at = target.getBoundingClientRect();
    // A frame later, any scroll that brought a focused element into view is done.
    timer = setTimeout(() => { frame = requestAnimationFrame(place); }, wait);
  };
  const owner = event => event.target.closest?.('[data-tooltip]');
  document.addEventListener('pointerover', event => {
    const target = owner(event);
    if (target && target !== anchor && event.pointerType !== 'touch') show(target, 300);
  });
  document.addEventListener('pointerout', event => {
    if (anchor && owner(event) === anchor && !anchor.contains(event.relatedTarget)) hide();
  });
  document.addEventListener('focusin', event => {
    const target = owner(event);
    if (target?.matches(':focus-visible')) show(target, 0);
  });
  document.addEventListener('focusout', event => { if (owner(event) === anchor) hide(); });
  document.addEventListener('keydown', event => { if (event.key === 'Escape') hide(); }, true);
  document.addEventListener('click', hide, true);
  document.addEventListener('scroll', () => {
    if (!anchor) return;
    const now = anchor.getBoundingClientRect();
    // A late event for the scroll that revealed the anchor changes nothing.
    if (Math.abs(now.x - at.x) > 1 || Math.abs(now.y - at.y) > 1) hide();
  }, true);
}
