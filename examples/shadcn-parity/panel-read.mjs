// What a click opens over the page, as it is at one time: the elements that paint and were not
// there before. The functions run in the page, but `panelOf`.

// Visible whatever its opacity: a panel that fades in starts at none.
const VISIBLE = '{ visibilityProperty: true }';

/** Marks what is there before the click. */
export const PANEL_MARK = `window.__panelParts = []; window.__panelBefore = new Set([...document.querySelectorAll('body *')]
  .filter(el => el.checkVisibility(${VISIBLE})))`;

/**
 * Each element that has appeared and paints, and the `::backdrop` of a modal dialog, always at
 * the same index: its box as painted, its opacity with that of its ancestors, the alpha of its
 * background, and the index of the nearest of them around it. Null when it is not there.
 * `skip` is what the page has for assistive technology and input only.
 */
export const panelSnap = skip => `(() => {
  const parts = window.__panelParts, skip = ${JSON.stringify(skip)};
  const paints = el => {
    const s = getComputedStyle(el);
    return s.backgroundColor !== 'rgba(0, 0, 0, 0)' || s.boxShadow !== 'none' || parseFloat(s.borderTopWidth) > 0;
  };
  // Of \`rgba(r, g, b, a)\` or a colour that ends in \`/ a)\`; one without either is opaque.
  const alphaOf = colour => Number(colour.match(/(?:\\/|^rgba\\([^)]*,)\\s*([\\d.]+)\\)$/)?.[1] ?? 1);
  for (const el of document.querySelectorAll('body *')) {
    if (window.__panelBefore.has(el) || parts.includes(el) || el.ownerSVGElement || (skip && el.closest(skip))) continue;
    if (el.checkVisibility(${VISIBLE}) && paints(el)) parts.push(el);
  }
  for (const dialog of document.querySelectorAll('dialog:modal')) {
    if (!parts.some(part => part.dialog === dialog)) parts.push({ dialog });
  }
  const rounded = value => Math.round(value * 1000) / 1000;
  return parts.map(el => {
    if (el.dialog) {
      if (!el.dialog.matches(':modal')) return null;
      const s = getComputedStyle(el.dialog, '::backdrop');
      return { x: 0, y: 0, width: innerWidth, height: innerHeight, opacity: rounded(Number(s.opacity)), alpha: alphaOf(s.backgroundColor), around: -1 };
    }
    const r = el.getBoundingClientRect();
    if (!el.isConnected || !el.checkVisibility(${VISIBLE}) || !(r.width > 0 && r.height > 0)) return null;
    let opacity = 1, around = -1;
    for (let node = el; node; node = node.parentElement) {
      opacity *= Number(getComputedStyle(node).opacity);
      if (around < 0 && node !== el) around = parts.indexOf(node);
    }
    return { x: r.x, y: r.y, width: r.width, height: r.height, opacity: rounded(opacity), alpha: alphaOf(getComputedStyle(el).backgroundColor), around };
  });
})()`;

/**
 * The indexes of the panel and the backdrop among the parts of `panelSnap`, -1 without one: the
 * backdrop covers the window, the panel is the largest of the outermost others that is not within
 * the control. With no `control` none is left out, as for a menu that opens at the pointer.
 */
export function panelOf(parts, control, window) {
  const covers = part => part.width * part.height >= 0.9 * window.width * window.height;
  const within = r => Boolean(control) && r.x >= control.x - 2 && r.y >= control.y - 2 && r.x + r.width <= control.x + control.width + 2 && r.y + r.height <= control.y + control.height + 2;
  const fits = part => part && !covers(part) && !within(part);
  const outermost = part => { for (let i = part.around; i >= 0; i = parts[i]?.around ?? -1) if (fits(parts[i])) return false; return true; };
  let panel = -1;
  parts.forEach((part, i) => {
    if (fits(part) && outermost(part) && !(parts[panel]?.width * parts[panel]?.height >= part.width * part.height)) panel = i;
  });
  return { panel, backdrop: parts.findIndex(part => part && covers(part) && part.alpha !== 0) };
}
