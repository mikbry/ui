// Reads the texts and controls of a pane for viewer-structure.mjs, in page
// coordinates. The WebGPU pane is what its canvas paints together with the
// page's own elements over it.
import { paintedStyle, parse } from './measured/style.mjs';

// What the canvas page has for assistive technology and input only.
export const CANVAS_HIDDEN = ['canvas', '#result', '#fallback', '[data-mikui-focus-sentinel]', '[data-mikui-canvas-link]',
  '[data-mikui-canvas-file-input]', '[data-mikui-canvas-text-input]'].join(',');

/** The boxes of the examples `ids`. Runs in the page. */
export function domRows(ids) {
  return ids.map(id => {
    const row = document.querySelector(`[data-example="${id}"], .sample-id-${id}, .button-sample-${id}`);
    if (!row) return null;
    const r = row.getBoundingClientRect();
    return { id, x: r.x, y: r.y, width: r.width, height: r.height };
  }).filter(Boolean);
}

// Runs in the page, on its elements.
function readDom(parse, paintedStyle, skip, opened, overlay, motion) {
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
  const painted = value => parse([value])[0][3] > 0;
  // The colour behind what `el` draws: its background and those below it. Null where that is not known:
  // over a picture or a gradient, and on the canvas page where only the canvas is behind.
  const surfaceOf = el => {
    // What is inside a group with an opacity lies over what is behind the group.
    let from = el;
    for (let node = el; node && node !== document.body; node = node.parentElement) if (Number(getComputedStyle(node).opacity) < 1) from = node.parentElement;
    const layers = [];
    for (let node = from; node; node = node.parentElement) {
      if (skip && (node === document.body || node === document.documentElement)) return null;
      const s = getComputedStyle(node);
      // An image 1px thin that is not repeated is a line, as between two rows, and hides nothing.
      const line = s.backgroundRepeat === 'no-repeat' && s.backgroundSize.split(' ').includes('1px');
      if (s.backgroundImage && s.backgroundImage !== 'none' && !line) return null;
      const layer = colour(s.backgroundColor, 1);
      if (layer[3]) layers.push(layer);
      if (layer[3] === 1) break;
    }
    return layers.reverse().reduce((under, [r, g, b, a]) => [r, g, b].map((v, i) => Math.round(v * a + under[i] * (1 - a))), [255, 255, 255]);
  };
  // Whether `el` itself shows anything, its text and children aside. A wrapper does not.
  const paints = el => {
    if (el instanceof SVGElement || ['img', 'canvas', 'video', 'input', 'select', 'textarea', 'hr', 'progress'].includes(el.localName)) return true;
    return [null, '::before', '::after'].some(pseudo => {
      const s = getComputedStyle(el, pseudo);
      if (pseudo && ['none', 'normal'].includes(s.content)) return false;
      return painted(s.backgroundColor) || s.backgroundImage !== 'none'
        || ['Top', 'Right', 'Bottom', 'Left'].some(side => s[`border${side}Style`] !== 'none' && parseFloat(s[`border${side}Width`]) > 0 && painted(s[`border${side}Color`]))
        || (s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0 && painted(s.outlineColor))
        || shadows(s).some(({ lengths, color }) => lengths.some(Boolean) && painted(color));
    });
  };
  const shadows = s => (s.boxShadow === 'none' ? [] : s.boxShadow.split(/,(?![^(]*\))/).map(shadow => ({
    lengths: shadow.match(/-?[\d.]+px/g)?.map(parseFloat) ?? [], color: shadow.replace(/(\s-?[\d.]+px)+|\sinset/g, '').trim(), inset: /\sinset/.test(shadow),
  })));
  // The boxes that clip `el`, its own only with `own`, along its containing blocks.
  const clipsOf = (el, own = true) => {
    const clips = [];
    let position = 'static';
    for (let node = el; node && node !== document.body && node !== document.documentElement; node = node.parentElement) {
      const s = getComputedStyle(node);
      if (position === 'fixed') break;
      if (position === 'absolute' && s.position === 'static' && s.transform === 'none') continue;
      position = s.position;
      if ((own || node !== el) && (s.overflowX !== 'visible' || s.overflowY !== 'visible')) clips.push(node.getBoundingClientRect());
    }
    return clips;
  };
  const meets = (r, clips) => clips.every(c => r.x < c.right && r.x + r.width > c.left && r.y < c.bottom && r.y + r.height > c.top);

  // A word of which the middle is clipped away is not visible.
  const visible = (r, clips) => clips.every(c => {
    const x = r.x + r.width / 2, y = r.y + r.height / 2;
    return x >= c.left && x <= c.right && y >= c.top && y <= c.bottom;
  });
  const boxOf = rects => {
    const x = Math.min(...rects.map(r => r.x)), y = Math.min(...rects.map(r => r.y));
    return { x, y, width: Math.max(...rects.map(r => r.x + r.width)) - x, height: Math.max(...rects.map(r => r.y + r.height)) - y };
  };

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
      const part = { piece, spaced, x: r.x, y: r.y, width: r.width, height: r.height };
      if (!line || Math.abs(r.y + r.height / 2 - line[0].y - line[0].height / 2) > r.height / 2) lines.push([part]);
      else line.push(part);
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
  // A line of which a part is clipped keeps the words that are visible, and states the whole in `clipped`.
  const seen = (parts, clips, how) => {
    const words = list => transformed(list.map((p, i) => (i && p.spaced ? ' ' : '') + p.piece).join(''), how);
    const kept = parts.filter(p => visible(p, clips));
    if (kept.length === parts.length) return { text: words(parts), ...boxOf(parts) };
    const box = boxOf(kept.length ? kept : parts), whole = boxOf(parts);
    // `full` is the left edge of the whole line, from that of the box, and its width.
    return { text: words(kept), ...box, clipped: words(parts), full: [whole.x - box.x, whole.width] };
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
    const ground = surfaceOf(el);
    for (const parts of lines) {
      if (meets(boxOf(parts), clips)) texts.push({ ...seen(parts, clips, how), ...style, ground, block: blockOf(el) });
    }
  }

  const measure = new OffscreenCanvas(1, 1).getContext('2d');
  // What CSS `content` writes: a string, or a counter. Its alternative text is for screen readers.
  const CONTENT = /^(?:"((?:[^"\\]|\\.)*)"|counter\(([\w-]+)\))(?:\s*\/\s*"[^"]*")?$/;
  // The value of the counter `name` at `el`: its nearest reset, and what is added from there on.
  const counted = (el, name) => {
    const of = (node, property) => {
      const words = (getComputedStyle(node)[property] ?? '').split(' ');
      return words.includes(name) ? Number(words[words.indexOf(name) + 1]) : null;
    };
    let from = el;
    while (from && of(from, 'counterReset') === null) from = from.parentElement;
    if (!from) return null;
    let value = of(from, 'counterReset');
    for (const node of [from, ...from.querySelectorAll('*')]) {
      if (getComputedStyle(node).display !== 'none') value += of(node, 'counterIncrement') ?? 0;
      if (node === el) return value;
    }
    return null;
  };
  // The words of a pseudo-element, where its box is known: placed by `left` and `top` in its element,
  // or the first item of a grid. Elsewhere no place of it can be read, and nothing is said.
  let generated = 0;
  for (const el of document.querySelectorAll('body *')) {
    for (const pseudo of ['::before', '::after']) {
      const s = getComputedStyle(el, pseudo);
      const found = CONTENT.exec(s.content);
      if (!found || s.display === 'none' || s.visibility !== 'visible' || !shown(el)) continue;
      const words = found[2] ? counted(el, found[2]) : found[1];
      const own = getComputedStyle(el), r = el.getBoundingClientRect();
      const absolute = s.position === 'absolute' && own.position !== 'static';
      const first = pseudo === '::before' && s.position === 'static' && own.display.endsWith('grid') && own.direction === 'ltr';
      // Symbols alone, as a tick, are a picture, as an icon is.
      if (!String(words ?? '').trim() || /^\p{So}+$/u.test(words) || !(absolute || first)) continue;
      const text = transformed(String(words), s.textTransform), style = styleOf(el, pseudo);
      const px = (of, name) => parseFloat(of[name]) || 0;
      const width = px(s, 'width'), height = px(s, 'lineHeight') || style.size * 1.2;
      measure.font = `${s.fontStyle} ${style.weight} ${style.size}px ${s.fontFamily}`;
      const wide = absolute ? width : measure.measureText(text).width;
      const x = r.x + px(own, 'borderLeftWidth') + (absolute ? px(s, 'left') : px(own, 'paddingLeft') + (['end', 'right'].includes(s.textAlign) ? width - wide : 0));
      const place = { x, y: r.y + px(own, 'borderTopWidth') + px(absolute ? s : own, absolute ? 'top' : 'paddingTop'), width: wide, height };
      if (meets(place, clipsOf(el))) texts.push({ text, ...place, ...style, ground: surfaceOf(el), block: `generated ${generated++}` });
    }
  }

  // The value or the placeholder of a field, placed as the field lays it out.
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
      // A text that the field cuts is as wide as the field, whatever the text measures.
      const capped = measure.measureText(line).width > width;
      if (line && meets(place, clips)) {
        texts.push({ ...place, ...style, ...(capped && { capped }), ground: surfaceOf(el), role: placeholder ? 'placeholder' : 'value', block: `field ${n}` });
      }
    });
  }

  const ACTS = { a: 'link', button: 'button', select: 'select', textarea: 'input', summary: 'button' };
  // What an element is, by its role, its tag or its slot; empty without a name.
  const kindOf = el => {
    const tag = el.localName, role = el.getAttribute('role'), slot = el.dataset.slot ?? '';
    const typed = tag === 'input' ? { checkbox: 'checkbox', radio: 'radio', range: 'slider', button: 'button', submit: 'button' }[el.type] ?? 'input' : null;
    let kind = role ?? typed ?? ACTS[tag] ?? slot;
    if (role === 'combobox') kind = tag === 'input' ? 'input' : 'select';
    if (role === 'textbox') kind = 'input';
    // A role that says "nothing here" does not take a part its name.
    return ['presentation', 'none', 'generic', 'img'].includes(kind) ? slot : kind;
  };
  // The box of a part that is large enough to see and not clipped away.
  const placed = el => {
    const r = el.getBoundingClientRect();
    return r.width <= 0 || r.height <= 0 || (r.width <= 1 && r.height <= 1) || !meets(r, clipsOf(el, false)) ? null : r;
  };
  // The box of `el`, its four edges and the surface behind it.
  const drawn = (el, r) => {
    const s = getComputedStyle(el);
    const edges = ['Top', 'Right', 'Bottom', 'Left'].map(side => {
      const width = s[`border${side}Style`] === 'none' ? 0 : parseFloat(s[`border${side}Width`]) || 0;
      const color = width ? colour(s[`border${side}Color`], paintedStyle(el).opacity) : null;
      // A dashed or dotted line says so.
      const style = s[`border${side}Style`];
      return color?.[3] ? { width, color, ...(style !== 'solid' && { style }) } : { width: 0, color: null };
    });
    // An edge that is a shadow is not a border, and not the lack of one.
    const ring = !edges.some(edge => edge.width) && shadows(s).some(({ lengths: [x, y, blur, spread], color }) => x === 0 && y === 0 && blur === 0 && spread > 0 && painted(color));
    const alike = edges.every(edge => JSON.stringify(edge) === JSON.stringify(edges[0]));
    const radius = edges.some(edge => edge.width) && radiusOf(s, r);
    // A blurred shadow outside lies beside the line, and is not told from it in the pixels.
    const soft = radius && shadows(s).some(({ lengths: [, , blur], color, inset }) => !inset && blur > 0 && painted(color));
    // Where a ring lies outside the box, in CSS pixels: a shadow that only spreads, or an outline.
    const spread = Math.max(0, ...shadows(s).filter(({ lengths: [x, y, blur, by], color, inset }) => !inset && x === 0 && y === 0 && blur === 0 && by > 0 && painted(color)).map(shadow => shadow.lengths[3]));
    const offset = Math.max(0, parseFloat(s.outlineOffset) || 0), line = s.outlineStyle !== 'none' && painted(s.outlineColor) ? parseFloat(s.outlineWidth) || 0 : 0;
    const band = spread ? { from: 0, to: spread } : line && { from: offset, to: offset + line };
    // The corners of a part without a border, for what is inside them.
    const corners = !radius && radiusOf(s, r);
    return {
      ...box(r), border: ring ? 'ring' : alike ? edges[0] : { edges }, ...(radius && { radius }), ...(corners && corners.some(Boolean) && { corners }),
      ...(soft && { shadow: true }), ...(band && { ring: band }), ground: surfaceOf(el),
    };
  };
  // The radii of the outer corners as painted, from the top left on: those that do not fit the box are scaled down.
  const radiusOf = (s, r) => {
    const px = (value, of) => (value.endsWith('%') ? (parseFloat(value) / 100) * of : parseFloat(value));
    const [across, down] = [0, 1].map(axis => ['TopLeft', 'TopRight', 'BottomRight', 'BottomLeft'].map(corner => {
      const [h, v = h] = (s[`border${corner}Radius`] || '0px').split(' ');
      return px(axis ? v : h, axis ? r.height : r.width);
    }));
    const fit = Math.min(1, r.width / (across[0] + across[1]), r.width / (across[3] + across[2]), r.height / (down[0] + down[3]), r.height / (down[1] + down[2]));
    return across.map((h, i) => Math.round(Math.min(h, down[i]) * fit * 100) / 100);
  };
  // Whether something is drawn within a part that paints nothing itself.
  const holds = el => [...el.querySelectorAll('*')].some(child => placed(child) && shown(child) && paints(child));
  const controls = [];
  for (const el of document.querySelectorAll('button,a[href],input:not([type=hidden]),select,textarea,summary,[role],[data-slot]')) {
    const tag = el.localName, slot = el.dataset.slot ?? '';
    if (el instanceof SVGElement && !slot) continue;
    const kind = kindOf(el);
    // A transparent native select over what is seen is still the control.
    const unseenSelect = tag === 'select' && !shown(el) && !skipped(el) && el.checkVisibility({ visibilityProperty: true }) && !unseen(el);
    if (!kind || !(unseenSelect || shown(el))) continue;
    const r = placed(el);
    if (!r) continue;
    const is = [['disabled', el.matches(':disabled,[aria-disabled="true"],[data-disabled]:not([data-disabled="false"])')],
      ['invalid', el.getAttribute('aria-invalid') === 'true'], ['checked', el.checked === true || el.getAttribute('aria-checked') === 'true'],
      ['pressed', el.getAttribute('aria-pressed') === 'true']].filter(([, so]) => so).map(([word]) => word).join(', ');
    controls.push({
      ...(is && { is }), kind, slot, label: el.getAttribute('aria-label') || el.textContent.trim().replace(/\s+/g, ' ') || el.placeholder || '',
      ...drawn(el, r), ...(unseenSelect && { border: 'unseen' }), ...(!paints(el) && { bare: true, ...(holds(el) && { holds: true }) }),
    });
  }
  // What is drawn without a name: of an svg the outer element, which only a slot names.
  const unnamed = [];
  for (const el of document.querySelectorAll('body *')) {
    if (el.ownerSVGElement || (el instanceof SVGElement ? el.dataset.slot : kindOf(el))) continue;
    const r = placed(el);
    if (r && shown(el) && paints(el)) unnamed.push(drawn(el, r));
  }
  // The boxes of the Spinners, by part or role: an svg without a slot is listed without a name above.
  // One inside a Button or Badge of mikui has neither, only its class; so has an icon that the
  // reference turns in the place of a Spinner.
  const spinners = [...document.querySelectorAll('[data-slot="spinner"],[role="status"],.mikui-spinner,svg.animate-spin')].flatMap(el => {
    const r = placed(el);
    return r && shown(el) && Math.abs(r.width - r.height) <= 0.5 ? [box(r)] : [];
  });
  // For a change in time: what a pseudo-element draws, as the thumb of a switch on the DOM pane. Its place
  // is that of its own `left` and `top`, else at the start and in the middle, moved by its translation.
  for (const el of motion ? document.querySelectorAll('body *') : []) {
    if (el instanceof SVGElement || !placed(el) || !shown(el)) continue;
    for (const pseudo of ['::before', '::after']) {
      const s = getComputedStyle(el, pseudo), own = getComputedStyle(el);
      if (['none', 'normal'].includes(s.content) || !painted(s.backgroundColor)) continue;
      const r = el.getBoundingClientRect(), width = parseFloat(s.width), height = parseFloat(s.height);
      const px = (value, of) => (value.match(/-?[\d.]+(px|%)/g) ?? []).reduce((sum, term, i, all) => sum + (term.endsWith('%') ? (parseFloat(term) / 100) * of : parseFloat(term))
        * (i && value.includes(` - ${term.replace('-', '')}`) ? -1 : 1), 0);
      const [across = '', down = ''] = s.translate === 'none' ? [] : s.translate.split(/\s+(?![^(]*\))/);
      const shift = new DOMMatrix(s.transform === 'none' ? undefined : s.transform);
      const at = (side, fallback) => (s[side].endsWith('px') ? parseFloat(s[side]) : fallback);
      const x = r.x + at('left', parseFloat(own.borderLeftWidth) + parseFloat(own.paddingLeft)) + px(across, width) + shift.e;
      const y = r.y + at('top', (r.height - height) / 2) + px(down, height) + shift.f;
      if (width > 0 && height > 0) unnamed.push({ x, y, width, height, border: null, ground: colour(s.backgroundColor, paintedStyle(el).opacity) });
    }
  }
  // The panel of the control `opened`: of what paints and was not visible before (`__before`), the
  // largest of the outermost, without what covers the window and what is within the control.
  let panel = null, field = null;
  if (opened) {
    const within = r => r.x >= opened.x - 2 && r.y >= opened.y - 2 && r.right <= opened.x + opened.width + 2 && r.bottom <= opened.y + opened.height + 2;
    const found = new Set([...document.querySelectorAll('body *')].filter(el => {
      if (window.__before.has(el) || el.ownerSVGElement) return false;
      const r = placed(el);
      return r && !within(r) && r.width * r.height < 0.9 * innerWidth * innerHeight && shown(el) && paints(el);
    }));
    const outermost = el => { for (let node = el.parentElement; node; node = node.parentElement) if (found.has(node)) return false; return true; };
    for (const r of [...found].filter(outermost).map(el => el.getBoundingClientRect())) {
      if (r.width * r.height > (panel ? panel.width * panel.height : 0)) panel = box(r);
    }
  }
  // The field of `opened`, which its panel is placed against: the control, or else the box with a
  // border that is hardly higher and holds it, as that of a text input with its buttons. What is
  // no text input fills its field, so that a button at the end of one stays itself.
  const at = r => ['x', 'y', 'width', 'height'].every(side => Math.abs(r[side] - opened?.[side]) <= 1);
  const control = opened && [...document.querySelectorAll('button,input,[role=combobox]')].find(el => at(el.getBoundingClientRect()));
  for (let node = control; node && node !== document.body && !field; node = node.parentElement) {
    const s = getComputedStyle(node), r = node.getBoundingClientRect();
    if (r.height > opened.height + 16 || (control.localName !== 'input' && (opened.x - r.x > 12 || r.right - opened.x - opened.width > 12))) break;
    if (s.borderTopStyle !== 'none' && parseFloat(s.borderTopWidth) > 0 && painted(s.borderTopColor)) field = box(r);
  }
  // The boxes that scroll, one entry for each axis, with the scrollbar there is: one that the page
  // paints as elements, or the browser's own. `box` is the inside of the borders.
  const inside = el => {
    const s = getComputedStyle(el), r = el.getBoundingClientRect();
    const [top, right, bottom, left] = ['Top', 'Right', 'Bottom', 'Left'].map(side => parseFloat(s[`border${side}Width`]) || 0);
    return { x: r.x + left, y: r.y + top, width: r.width - left - right, height: r.height - top - bottom, top, right, bottom, left };
  };
  const inner = ({ x, y, width, height }) => ({ x, y, width, height });
  const AXES = { y: ['height', 'width', 'Height', 'Width'], x: ['width', 'height', 'Width', 'Height'] };
  const scrolls = [], elements = new Map();
  for (const bar of document.querySelectorAll('[data-slot$="scrollbar"]')) {
    const owner = bar.closest('[data-slot="scroll-area"]') ?? bar.parentElement;
    if (!shown(bar) || !placed(bar)) continue;
    const axis = bar.dataset.orientation === 'horizontal' ? 'x' : 'y';
    const view = owner.querySelector('[data-slot="scroll-area-viewport"]') ?? owner;
    const thumb = bar.querySelector('[data-slot$="thumb"]');
    const [, across, , Across] = AXES[axis];
    const box = inside(owner);
    elements.set(owner, `${elements.get(owner) ?? ''}${axis}`);
    scrolls.push({
      box: inner(box), axis, bar: true, track: inner(bar.getBoundingClientRect()), ...(thumb && { thumb: inner(thumb.getBoundingClientRect()) }),
      room: box[across] - view[`client${Across}`],
    });
  }
  for (const el of document.querySelectorAll('body *')) {
    if (el instanceof SVGElement) continue;
    const s = getComputedStyle(el);
    for (const [axis, [along, across, Along, Across]] of Object.entries(AXES)) {
      const overflow = axis === 'y' ? s.overflowY : s.overflowX;
      if (!['auto', 'scroll'].includes(overflow) || el[`scroll${Along}`] - el[`client${Along}`] <= 1 || !shown(el) || !placed(el)) continue;
      const owner = el.matches('[data-slot="scroll-area-viewport"]') ? el.closest('[data-slot="scroll-area"]') ?? el : el;
      if (elements.get(owner)?.includes(axis)) continue;
      const box = inside(el), borders = axis === 'y' ? box.left + box.right : box.top + box.bottom;
      const gutter = Math.max(0, el[`offset${Across}`] - el[`client${Across}`] - borders);
      // A browser that draws its bars over the content gives them no gutter.
      const bar = s.scrollbarWidth !== 'none' && (gutter > 0 || overlay);
      const entry = { box: inner(inside(owner)), axis, bar, room: gutter };
      if (bar && gutter > 0) {
        // Where `client` starts after the border, a bar is before the content.
        const before = (axis === 'y' ? el.clientLeft - box.left : el.clientTop - box.top) > 0;
        const length = el[`client${Along}`], at = axis === 'y' ? 'x' : 'y', from = axis === 'y' ? 'y' : 'x';
        entry.track = { [at]: box[at] + (before ? 0 : box[across] - gutter), [from]: box[from], [across]: gutter, [along]: length };
      }
      scrolls.push(entry);
    }
  }
  // The rows of tables, which have no name of their own in the canvas.
  const tableRows = [...document.querySelectorAll('tr')].filter(el => shown(el) && placed(el))
    .map(el => ({ ...box(placed(el)), section: el.parentElement.localName, line: parseFloat(getComputedStyle(el).borderBottomWidth) > 0 }));
  const ground = colour(getComputedStyle(document.body).backgroundColor, 1);
  return { background: ground[3] ? ground.slice(0, 3) : [255, 255, 255], texts, controls, unnamed, spinners, scrolls, ...(tableRows.length && { tableRows }), ...(opened && { panel, ...(field && { field }) }) };
}

/**
 * Which bars the browser of the page draws: `classic` ones beside the content,
 * or `overlay` ones over it. Runs in the page.
 */
function barKind() {
  const probe = document.body.appendChild(document.createElement('div'));
  probe.style.cssText = 'position:absolute;visibility:hidden;width:100px;height:100px;overflow:scroll';
  const kind = probe.offsetWidth > probe.clientWidth ? 'classic' : 'overlay';
  probe.remove();
  return kind;
}

// The panel of what is open, in the canvas: the front overlay, the open list of a Select, or the
// open dialog. No export states that of a Context Menu or a Combobox.
function canvasPanel(api) {
  const boxed = ([x, y, width, height]) => ({ x, y, width, height });
  return JSON.parse(api.debug_anchored_overlays()).layers?.at(-1)
    ?? (JSON.parse(api.debug_select_lists()) ?? []).filter(list => list.open).map(list => boxed(list.panel))[0]
    ?? [...JSON.parse(api.debug_dialogs()), ...JSON.parse(api.debug_alert_dialogs())].findLast(dialog => dialog.open && dialog.panel)?.panel;
}

/** The box of the panel that the canvas states, in page coordinates, or null. */
export const CANVAS_PANEL = `import('./pkg-canvas/shadcn_parity.js').then(api => {
  const panel = (${canvasPanel})(api), at = document.querySelector('canvas').getBoundingClientRect();
  return panel ? { x: panel.x + at.x, y: panel.y + at.y, width: panel.width, height: panel.height } : null;
})`;

// Runs in the canvas page: what the canvas paints.
function readCanvas(api, motion) {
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
    // The canvas has its own name for some roles: the Switch is a `toggle`, and a button that opens something says what.
    kind = { toggle: 'switch', toggle_button: 'button', disclosure_trigger: 'button', alert_dialog_trigger: 'button', spinner: 'status' }[kind] ?? kind;
    if (c.href !== undefined || (['button', 'badge'].includes(kind) && linked(c))) kind = 'link';
    const common = { x: c.x, y: c.y, width: c.width, height: c.height, border: null };
    controls.push(place({ ...common, kind, slot: c.slot ?? '', label: c.label || c.text || c.placeholder || '', placeholder: c.placeholder ?? undefined }));
    for (const row of c.open ? c.rows ?? [] : []) {
      controls.push(place({ ...common, kind: row.index === null ? 'select-label' : 'option', slot: '', label: row.label, x: row.x, y: row.y, width: row.width, height: row.height }));
    }
  }
  const rows = JSON.parse(api.debug_example_rows()).map(place);
  // For a change in time: the shapes of the recipes. The one with the box of a control is its
  // background; any other, as the thumb of a switch, is drawn without a name.
  const unnamed = [];
  (motion ? JSON.parse(api.debug_painted_shapes()) ?? [] : []).forEach((node, n) => node.shapes.forEach((shape, i) => {
    const [x, y, width, height] = shape.rect;
    const alpha = (shape.fill?.[3] ?? 0) * shape.opacity * shape.layers.reduce((all, layer) => all * layer.opacity, 1);
    if (!(width > 0 && height > 0)) return;
    const part = place({ x, y, width, height, border: null, label: `shape ${n + 1}.${i + 1}`, ground: alpha < 0.01 ? [0, 0, 0, 0] : [...shape.fill.slice(0, 3).map(channel), Math.round(alpha * 1000) / 1000] });
    const control = controls.find(c => ['x', 'y', 'width', 'height'].every(side => Math.abs(c[side] - part[side]) <= 1));
    // An empty fill is a colour too, as that of a box before it is checked.
    if (control) control.ground = alpha < 0.01 ? control.ground ?? part.ground : part.ground;
    else if (alpha >= 0.01) unnamed.push(part);
  }));
  const panel = canvasPanel(api);
  // The bars as the painter drew them. Null on a build that does not state them.
  const scrolls = api.debug_scrollbars && JSON.parse(api.debug_scrollbars()).map(({ box, track, thumb }) => ({
    box: place(box), axis: track.height >= track.width ? 'y' : 'x', bar: true, track: place(track), thumb: place(thumb),
  }));
  return { rows, texts, controls, ...(motion && { unnamed }), scrolls: scrolls ?? null, panel: panel ? place(panel) : null };
}

const DOM = (skip, opened, overlay, motion = false) => `(${readDom})(${parse}, ${paintedStyle}, ${JSON.stringify(skip)}, ${JSON.stringify(opened)}, ${overlay}, ${motion})`;
// The rows with the texts and controls: opening or choosing can move and grow a row.
const DOM_PAGE = (ids, opened, overlay, motion) => `({ rows: (${domRows})(${JSON.stringify(ids)}), ...${DOM('', opened, overlay, motion)} })`;

/**
 * `{ rows, texts, controls }` of a loaded pane, as it is now. `rows` are those of
 * the pane when it was loaded, of which only the ids are used. With `control`, the
 * box of the control that was opened, it also states that box, the box of its
 * `panel` and the `window`, and `atPointer` of a control that opens at the pointer.
 * On the DOM the box is that of the control's field, as the canvas states it.
 * `scrolls` are the boxes that scroll and their bars. With `bars`, which needs a
 * browser that shows its own, it also states their `barKind`. With `motion`, it also states what
 * pseudo-elements draw and the shapes that the canvas paints, for a change in time.
 */
export async function readPage(pane, rows, control = null, { bars = false, motion = false } = {}) {
  const opened = control && { x: control.x, y: control.y, width: control.width, height: control.height };
  const open = opened && { opened, ...(control.atPointer && { atPointer: true }), window: { width: pane.width, height: pane.height } };
  const kind = bars && await pane.page.evaluate(`(${barKind})()`);
  const overlay = kind === 'overlay';
  if (!pane.canvas) {
    const { field, ...page } = await pane.page.evaluate(DOM_PAGE(rows.map(row => row.id), opened, overlay, motion));
    // A control that opens at the pointer was pressed in its own middle.
    return { ...page, ...open, ...(kind && { barKind: kind }), ...(field && !control.atPointer && { opened: field }) };
  }
  const canvas = await pane.page.evaluate(`import('./pkg-canvas/shadcn_parity.js').then(api => { const canvasPanel = ${canvasPanel}; return (${readCanvas})(api, ${motion}); })`);
  // Reading the painted texts draws the frame again.
  await pane.settle();
  const over = await pane.page.evaluate(DOM(CANVAS_HIDDEN, opened, overlay));
  return {
    canvas: true, rows: canvas.rows, background: over.background, texts: [...canvas.texts, ...over.texts], controls: [...canvas.controls, ...over.controls],
    scrolls: canvas.scrolls && [...canvas.scrolls, ...over.scrolls], ...(motion && { unnamed: canvas.unnamed }), ...(kind && { barKind: kind }),
    // What the canvas has no overlay for is the page's own, as the calendar of a Date Picker.
    ...(open && { ...open, panel: canvas.panel ?? over.panel }),
  };
}
