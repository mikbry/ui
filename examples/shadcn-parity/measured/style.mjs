// What the page computes for an element's text, read the same way wherever two
// pages are compared. Both functions run in the page and are sent there as text,
// so each stands alone.

// Colours as the browser converts them, as `[r, g, b, a]`, each from 0 to 1.
// The alpha is read from the text, which 8 bits of premultiplied colour would lose.
export function parse(colors) {
  const context = new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
  return colors.map(color => {
    const match = /^(.*?)(?: \/ |, )([\d.]+)\)$/.exec(color);
    const alpha = match && /\/|^rgba/.test(color) ? Number(match[2]) : 1;
    const opaque = alpha === 1 || !match ? color : `${match[1].replace(/^rgba/, 'rgb')})`;
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = opaque;
    context.fillRect(0, 0, 1, 1);
    const data = context.getImageData(0, 0, 1, 1).data;
    return [data[0] / 255, data[1] / 255, data[2] / 255, data[3] === 0 ? 0 : alpha];
  });
}

// Colour, size and weight of an element or of its `pseudo` element, and the
// opacity of the element with that of everything around it.
export function paintedStyle(element, pseudo) {
  const style = getComputedStyle(element, pseudo);
  let opacity = pseudo ? Number(style.opacity) : 1;
  for (let node = element; node; node = node.parentElement) opacity *= Number(getComputedStyle(node).opacity);
  return { color: style.color, size: parseFloat(style.fontSize), weight: Number(style.fontWeight), opacity };
}
