import assert from 'node:assert/strict';
import test from 'node:test';
import { cornerAgrees } from './slider-corner.mjs';

const grey = value => [value / 255, value / 255, value / 255];
// The backdrop, track and range of each theme, in 8 bits, and the corner's
// pixel on the page and on the canvas as the Linux checks read them.
const CORNERS = [
  { name: 'light', backdrop: 255, track: 245, range: 23, page: 174, canvas: 165 },
  { name: 'light disabled', backdrop: 255, track: 250, range: 139, page: 214, canvas: 210 },
  { name: 'dark', backdrop: 10, track: 38, range: 229, page: 88, canvas: 100 },
  { name: 'dark disabled', backdrop: 10, track: 24, range: 119.5, page: 49, canvas: 55 },
];

for (const { name, backdrop, track, range, page, canvas } of CORNERS) {
  test(`the range's rounded end, ${name}: two rasterizers agree; a square end and no range do not`, () => {
    const agrees = found => cornerAgrees(grey(page), grey(found), grey(range), grey(backdrop));
    assert.ok(agrees(canvas));
    assert.ok(!agrees(range), 'a square end');
    assert.ok(!agrees(track), 'no range, the track alone');
    assert.ok(!agrees(backdrop), 'no range and no track');
  });
}
