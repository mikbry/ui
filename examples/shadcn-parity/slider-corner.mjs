// The corner's pixel of a direct target, at one device pixel to a CSS pixel: the
// range's rounded end covers about .38 of it, and Chrome's software rasterizer
// draws the page's at about .33. As shares of the way from the backdrop to the
// range's colour they are .055 apart at most; a square end has 1 and a missing
// range at most .13.
const RASTERIZERS = 0.06;
export const cornerAgrees = (expected, found, range, backdrop) => expected.every((value, i) => {
  const share = pixel => (pixel - backdrop[i]) / (range[i] - backdrop[i]);
  return Math.abs(share(found[i]) - share(value)) <= RASTERIZERS;
});

