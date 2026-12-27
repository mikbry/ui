// What an instance holds besides its parts, which the data does not store: read
// on the reference's page and on ours in the same state. "verify.content" names
// the elements, each with a selector on either side and the text it must show.
// Each text is compared by its colour, size and weight; each element by its
// opacity with that of everything around it, and by its place in the first
// part, counted from the side lines start on.
import { fill } from './measure.mjs';

// How far a place may be from the reference's, in CSS pixels.
export const PLACE = 0.05;

// The elements of one instance on `side`, "reference" or "web".
export const targets = (spec, specimen, side) => Object.entries(spec.verify.content ?? {})
  .map(([name, item]) => [name, fill(item[side], { specimen })]);

// Runs in the page.
function read(root, list, mirrored) {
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
    const found = document.querySelectorAll(selector);
    if (found.length !== 1) return [name, { count: found.length }];
    const box = found[0].getBoundingClientRect();
    let opacity = 1;
    for (let node = found[0]; node; node = node.parentElement) opacity *= Number(getComputedStyle(node).opacity);
    return [name, {
      count: 1,
      text: found[0].textContent,
      color: bytes(getComputedStyle(found[0]).color),
      size: parseFloat(getComputedStyle(found[0]).fontSize),
      weight: Number(getComputedStyle(found[0]).fontWeight),
      opacity,
      start: mirrored ? around.right - box.right : box.x - around.x,
      y: box.y - around.y,
      width: box.width,
      height: box.height,
    }];
  }));
}

export const contentOf = (cdp, evaluate, root, list, mirrored) =>
  evaluate(cdp, `(${read})(${JSON.stringify(root)}, ${JSON.stringify(list)}, ${mirrored})`);
