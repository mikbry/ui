// Reads the texts and controls of a pane for viewer-structure.mjs, in page
// coordinates. The WebGPU pane is what its canvas paints together with the
// page's own elements over it.
import { paintedStyle, parse } from './measured/style.mjs';

// What the canvas page has for assistive technology and input only.
export const CANVAS_HIDDEN = ['canvas', '#result', '#fallback', '[data-mikui-focus-sentinel]', '[data-mikui-canvas-link]',
  '[data-mikui-canvas-file-input]', '[data-mikui-canvas-text-input]'].join(',');

// Runs in the page, on its elements.
function readDom(parse, paintedStyle, skip) {
  const colour = (value, opacity) => {
    const [r, g, b, a] = parse([value])[0];
    return [...[r, g, b].map(v => Math.round(v * 255)), Math.round(a * opacity * 1000) / 1000];
  };
  const styleOf = (el, pseudo) => {
    const style = paintedStyle(el, pseudo);
    const value = el instanceof SVGElement ? getComputedStyle(el).fill : style.color;
    return { size: Math.round(style.size * 100) / 100, weight: style.weight, color: colour(value, style.opacity) };
  };
  const box = r => ({ x: r.x, y: r.y, width: r.width, height: r.height });
  const skipped = el => Boolean(skip) && Boolean(el.closest(skip));
  // For screen readers only.
  const unseen = el => {
    for (let node = el; node && node !== document.body; node = node.parentElement) {
      const s = getComputedStyle(node), r = node.getBoundingClientRect();
      if (s.clip === 'rect(0px, 0px, 0px, 0px)' || s.clipPath === 'inset(50%)' || (s.overflow !== 'visible' && r.width <= 1 && r.height <= 1)) return true;
    }
    return false;
  };
  const shown = el => !skipped(el) && el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && !unseen(el);
  // The boxes that clip `el`, its own included, along its containing blocks.
  const clipsOf = el => {
    const clips = [];
    let position = 'static';
    for (let node = el; node && node !== document.body && node !== document.documentElement; node = node.parentElement) {
      const s = getComputedStyle(node);
      if (position === 'fixed') break;
      if (position === 'absolute' && s.position === 'static' && s.transform === 'none') continue;
      position = s.position;
      if (s.overflowX !== 'visible' || s.overflowY !== 'visible') clips.push(node.getBoundingClientRect());
    }
    return clips;
  };
  const meets = (r, clips) => clips.every(c => r.x < c.right && r.x + r.width > c.left && r.y < c.bottom && r.y + r.height > c.top);

  // One entry per line of a text node, from the boxes of its words.
  const range = document.createRange();
  const rectsOf = (node, from, to) => {
    range.setStart(node, from);
    range.setEnd(node, to);
    return [...range.getClientRects()].filter(r => r.width > 0);
  };
  const linesOf = node => {
    const lines = [];
    const add = (piece, r, spaced) => {
      const line = lines.at(-1);
      if (!line || Math.abs(r.y + r.height / 2 - line.y - line.height / 2) > r.height / 2) {
        lines.push({ text: piece, x: r.x, y: r.y, width: r.width, height: r.height });
        return;
      }
      line.text += (spaced ? ' ' : '') + piece;
      const right = Math.max(line.x + line.width, r.right);
      line.x = Math.min(line.x, r.x);
      line.width = right - line.x;
    };
    for (const word of node.data.matchAll(/\S+/g)) {
      const rects = rectsOf(node, word.index, word.index + word[0].length);
      if (rects.length === 1) add(word[0], rects[0], true);
      else {
        for (let i = 0; i < word[0].length; i++) {
          const [r] = rectsOf(node, word.index + i, word.index + i + 1);
          if (r) add(word[0][i], r, i === 0);
        }
      }
    }
    return lines;
  };
  const transformed = (text, how) => (how === 'uppercase' ? text.toUpperCase() : how === 'lowercase' ? text.toLowerCase()
    : how === 'capitalize' ? text.replace(/(^|\s)(\S)/g, (_, space, c) => space + c.toUpperCase()) : text);

  // A paragraph with the inline elements in it is one block.
  const blocks = new Map();
  const blockOf = el => {
    while (el.parentElement && getComputedStyle(el).display === 'inline') el = el.parentElement;
    if (!blocks.has(el)) blocks.set(el, `dom ${blocks.size}`);
    return blocks.get(el);
  };
  const texts = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const el = node.parentElement;
    if (!node.data.trim() || !el || el.closest('script,style,select,textarea') || !shown(el)) continue;
    const lines = linesOf(node);
    if (!lines.length) continue;
    const style = styleOf(el), clips = clipsOf(el), how = getComputedStyle(el).textTransform;
    for (const line of lines) {
      if (meets(line, clips)) texts.push({ ...line, text: transformed(line.text, how), ...style, block: blockOf(el) });
    }
  }

  // The value or the placeholder of a field, placed as the field lays it out.
  const measure = new OffscreenCanvas(1, 1).getContext('2d');
  for (const [n, el] of [...document.querySelectorAll('input,textarea,select')].entries()) {
    if (!shown(el) || ['hidden', 'checkbox', 'radio', 'range', 'file', 'color'].includes(el.type)) continue;
    const select = el.localName === 'select';
    const value = select ? el.selectedOptions[0]?.label ?? '' : el.type === 'password' ? '•'.repeat(el.value.length) : el.value;
    const placeholder = !value && !select && el.placeholder;
    const text = value || placeholder;
    if (!text) continue;
    const s = getComputedStyle(el), r = el.getBoundingClientRect();
    if (r.width <= 1 || r.height <= 1) continue;
    const style = styleOf(el, placeholder ? '::placeholder' : undefined);
    const px = name => parseFloat(s[name]) || 0;
    const left = r.x + px('borderLeftWidth') + px('paddingLeft'), top = r.y + px('borderTopWidth') + px('paddingTop');
    const width = r.width - px('borderLeftWidth') - px('borderRightWidth') - px('paddingLeft') - px('paddingRight');
    const height = r.height - px('borderTopWidth') - px('borderBottomWidth') - px('paddingTop') - px('paddingBottom');
    measure.font = `${s.fontStyle} ${style.weight} ${style.size}px ${s.fontFamily}`;
    measure.letterSpacing = s.letterSpacing === 'normal' ? '0px' : s.letterSpacing;
    const lines = [];
    if (el.localName === 'textarea') {
      for (const hard of text.split('\n')) {
        let line = '';
        for (const word of hard.split(/\s+/).filter(Boolean)) {
          const longer = line ? `${line} ${word}` : word;
          if (line && measure.measureText(longer).width > width) {
            lines.push(line);
            line = word;
          } else line = longer;
        }
        lines.push(line);
      }
    } else lines.push(text);
    const lineHeight = parseFloat(s.lineHeight) || style.size * 1.2;
    const rtl = s.direction === 'rtl';
    const align = s.textAlign === 'center' ? 'center' : s.textAlign === 'right' || (s.textAlign === 'start' && rtl)
      || (s.textAlign === 'end' && !rtl) ? 'right' : 'left';
    const clips = clipsOf(el);
    lines.forEach((line, i) => {
      const wide = Math.min(width, measure.measureText(line).width);
      const place = {
        text: line, x: left + (align === 'left' ? 0 : align === 'right' ? width - wide : (width - wide) / 2),
        y: el.localName === 'textarea' ? top + i * lineHeight : top + (height - lineHeight) / 2, width: wide, height: lineHeight,
      };
      if (line && meets(place, clips)) texts.push({ ...place, ...style, role: placeholder ? 'placeholder' : 'value', block: `field ${n}` });
    });
  }

  const ACTS = { a: 'link', button: 'button', select: 'select', textarea: 'input', summary: 'button' };
  const controls = [];
  for (const el of document.querySelectorAll('button,a[href],input:not([type=hidden]),select,textarea,summary,[role],[data-slot]')) {
    const tag = el.localName, role = el.getAttribute('role'), slot = el.dataset.slot ?? '';
    if (el instanceof SVGElement && !slot) continue;
    const typed = tag === 'input' ? { checkbox: 'checkbox', radio: 'radio', range: 'slider', button: 'button', submit: 'button' }[el.type] ?? 'input' : null;
    let kind = role ?? typed ?? ACTS[tag] ?? slot;
    if (role === 'combobox') kind = tag === 'input' ? 'input' : 'select';
    if (role === 'textbox') kind = 'input';
    // A transparent native select over what is seen is still the control.
    const unseenSelect = tag === 'select' && !shown(el) && !skipped(el) && el.checkVisibility({ visibilityProperty: true }) && !unseen(el);
    if (!kind || ['presentation', 'none', 'generic', 'img'].includes(kind) || !(unseenSelect || shown(el))) continue;
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0 || (r.width <= 1 && r.height <= 1) || !meets(r, clipsOf(el.parentElement))) continue;
    const s = getComputedStyle(el);
    const width = s.borderTopStyle === 'none' ? 0 : parseFloat(s.borderTopWidth) || 0;
    const color = width ? colour(s.borderTopColor, paintedStyle(el).opacity) : null;
    // An edge that is a shadow is not a border, and not the lack of one.
    const ring = !color?.[3] && s.boxShadow.split(/,(?![^(]*\))/).some(shadow => {
      const [x, y, blur, spread] = shadow.match(/-?[\d.]+px/g)?.map(parseFloat) ?? [];
      return x === 0 && y === 0 && blur === 0 && spread > 0 && parse([shadow.replace(/(\s-?[\d.]+px)+|\sinset/g, '').trim()])[0][3] > 0;
    });
    controls.push({
      kind, slot, label: el.getAttribute('aria-label') || el.textContent.trim().replace(/\s+/g, ' ') || el.placeholder || '',
      ...box(r), border: unseenSelect ? 'unseen' : ring ? 'ring' : color?.[3] ? { width, color } : { width: 0, color: null },
    });
  }
  const ground = colour(getComputedStyle(document.body).backgroundColor, 1);
  return { background: ground[3] ? ground.slice(0, 3) : [255, 255, 255], texts, controls };
}

// Runs in the canvas page: what the canvas paints.
function readCanvas(api) {
  const at = document.querySelector('canvas').getBoundingClientRect();
  const place = item => ({ ...item, x: item.x + at.x, y: item.y + at.y });
  const channel = v => Math.round(v * 255);
  const texts = [];
  JSON.parse(api.debug_texts()).forEach((t, block) => {
    const alpha = Math.round(t.color[3] * t.opacity * 1000) / 1000;
    if (alpha < 0.01) return;
    const height = t.height / Math.max(1, t.lines.length);
    t.lines.forEach(([text, left, right], i) => texts.push(place({
      text, x: left, y: t.y + i * height, width: right - left, height,
      size: Math.round(t.size * 100) / 100, weight: t.weight, color: [...t.color.slice(0, 3).map(channel), alpha], block: `canvas ${block}`,
    })));
  });
  const controls = [];
  // A canvas link is an element over the canvas; the inspection does not name every one.
  const links = [...document.querySelectorAll('a[data-mikui-canvas-link][href]')].map(a => a.getBoundingClientRect());
  const linked = c => links.some(r => Math.abs(r.x - at.x - c.x) <= 1 && Math.abs(r.y - at.y - c.y) <= 1 && Math.abs(r.width - c.width) <= 1);
  const items = JSON.parse(api.debug_example_controls());
  // The inspection lists what a list has scrolled out of view too.
  const lists = items.filter(c => c.slot === 'select-content');
  const meets = (a, b) => a.y < b.y + b.height && a.y + a.height > b.y;
  const inList = c => !/^select-(item|label|group)$/.test(c.slot ?? '') || !lists.length || lists.some(list => meets(c, list));
  for (const c of items) {
    if (['icon', 'image', 'scroll-area'].includes(c.kind) || c.hidden || !(c.width > 0 && c.height > 0) || !inList(c)) continue;
    let kind = c.kind === 'textarea' ? 'input' : c.kind === 'combobox' ? (c.slot?.includes('input') ? 'input' : 'select') : c.kind;
    // The Switch is painted as a `toggle`.
    if (kind === 'toggle') kind = 'switch';
    if (c.href !== undefined || (['button', 'badge'].includes(kind) && linked(c))) kind = 'link';
    const common = { x: c.x, y: c.y, width: c.width, height: c.height, border: null };
    controls.push(place({ ...common, kind, slot: c.slot ?? '', label: c.label || c.text || c.placeholder || '', placeholder: c.placeholder ?? undefined }));
    for (const row of c.open ? c.rows ?? [] : []) {
      controls.push(place({ ...common, kind: row.index === null ? 'select-label' : 'option', slot: '', label: row.label, x: row.x, y: row.y, width: row.width, height: row.height }));
    }
  }
  const rows = JSON.parse(api.debug_example_rows()).map(place);
  return { rows, texts, controls };
}

const DOM = skip => `(${readDom})(${parse}, ${paintedStyle}, ${JSON.stringify(skip)})`;

/**
 * `{ rows, texts, controls }` of a loaded pane. `rows` are those of the pane
 * (`{ id, x, y, width, height }`); the canvas page is asked for them again.
 */
export async function readPage(pane, rows) {
  if (!pane.canvas) return { rows, ...await pane.page.evaluate(DOM('')) };
  const canvas = await pane.page.evaluate(`import('./pkg-canvas/shadcn_parity.js').then(${readCanvas})`);
  // Reading the painted texts draws the frame again.
  await pane.settle();
  const over = await pane.page.evaluate(DOM(CANVAS_HIDDEN));
  return { canvas: true, rows: canvas.rows, background: over.background, texts: [...canvas.texts, ...over.texts], controls: [...canvas.controls, ...over.controls] };
}
