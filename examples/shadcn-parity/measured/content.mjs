// What an instance holds besides its parts, which the data does not store: read
// on the reference's page and on ours in the same state. "verify.content" names
// the elements, each with a selector on either side and the text it must show.
// Each text is compared by its colour, size and weight; each element by its
// opacity with that of everything around it, and by its place in the first
// part, counted from the side lines start on.
import { fill } from './measure.mjs';
import { paintedStyle } from './style.mjs';

// How far a place may be from the reference's, in CSS pixels.
export const PLACE = 0.05;

// The elements of one instance on `side`, "reference" or "web".
export const targets = (spec, specimen, side) => Object.entries(spec.verify.content ?? {})
  .map(([name, item]) => [name, fill(item[side], { specimen })]);

// Runs in the page.
function read(paintedStyle, root, list, mirrored) {
  const context = new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
  const bytes = color => {
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    return [...context.getImageData(0, 0, 1, 1).data];
  };
  for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
  const around = document.querySelector(root).getBoundingClientRect();
  return Object.fromEntries(list.map(([name, selector]) => {
    // "::text" is the element's own text, which is no element.
    const [own, isText] = [selector.replace(/::text$/, ''), selector.endsWith('::text')];
    const found = document.querySelectorAll(own);
    if (found.length !== 1) return [name, { count: found.length }];
    let box = found[0].getBoundingClientRect();
    const style = paintedStyle(found[0]);
    if (isText) {
      const text = [...found[0].childNodes].filter(node => node.nodeType === Node.TEXT_NODE && node.textContent.trim());
      if (text.length !== 1) return [name, { count: text.length }];
      const range = document.createRange();
      range.selectNodeContents(text[0]);
      const { x, width } = range.getBoundingClientRect();
      // Its line box, which a centring flex box puts in the middle of what
      // its borders leave.
      const { lineHeight, borderTopWidth, borderBottomWidth } = getComputedStyle(found[0]);
      const height = parseFloat(lineHeight);
      const [top, bottom] = [parseFloat(borderTopWidth), parseFloat(borderBottomWidth)];
      box = { x, right: x + width, width, height, y: box.y + top + (box.height - top - bottom - height) / 2 };
    }
    return [name, {
      count: 1,
      text: found[0].textContent,
      ...style,
      color: bytes(style.color),
      start: mirrored ? around.right - box.right : box.x - around.x,
      y: box.y - around.y,
      width: box.width,
      height: box.height,
    }];
  }));
}

export const contentOf = (cdp, evaluate, root, list, mirrored) =>
  evaluate(cdp, `(${read})(${paintedStyle}, ${JSON.stringify(root)}, ${JSON.stringify(list)}, ${mirrored})`);
