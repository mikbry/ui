// Arithmetic oracle, NOT GPU measurements. Neutral OKLCH tokens from #549:
// surface L=.145; card L=.205. Alpha is coverage, never gamma encoded.
export const decode = x => x <= .04045 ? x / 12.92 : ((x + .055) / 1.055) ** 2.4;
export const encode = x => x <= .0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - .055;
export const byte = x => Math.round(x * 255);
export const surface = encode(.145 ** 3);
export const card = encode(.205 ** 3);
export const alphaForCssWhite = nominal => (decode(surface + (1 - surface) * nominal) - decode(surface)) / (1 - decode(surface));
// Both current card-shadow layers use authored alpha .1, scaled from .35;
// elevation_shadow_color divides by .6; shadow vertices multiply by .6.
const layer = alphaForCssWhite(.02 * (.1 / .35));
export const cases = [
  { name: 'zero', color: 0, alpha: 0 },
  { name: 'black-10pct', color: 0, alpha: .1 },
  { name: 'shipped-full-coverage', color: 1, alpha: 1 - (1 - layer) ** 2 },
  { name: 'white-css-03', color: 1, alpha: alphaForCssWhite(.03) },
];
export function predict(storage, { color, alpha }) {
  const quantize = storage === 'linear8' ? x => byte(x) / 255
    : storage === 'srgb8' ? x => decode(byte(encode(x)) / 255) : x => x;
  const background = quantize(decode(surface));
  const overlay = quantize(decode(color) * alpha + background * (1 - alpha));
  const interior = quantize(decode(card) * .92 + overlay * .08);
  return [background, overlay, interior].map(x => byte(encode(x)));
}
