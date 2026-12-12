import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decode, encode, cases, predict } from './model.mjs';

test('single presentation cannot recover a lost intermediate distinction', () => {
  const black = cases.find(x => x.name === 'black-10pct');
  const linear = predict('linear8', black);
  assert.equal(linear[0], linear[1]);
  assert.equal(linear[0], 13);
  for (const storage of ['srgb8', 'ideal']) {
    const [page, occlusion] = predict(storage, black);
    assert.ok(occlusion < page);
    assert.equal(page, 10);
  }
});

test('candidate storage separates the calibrated overlay from the card', () => {
  for (const storage of ['srgb8', 'ideal']) {
    const [page, halo, card] = predict(storage, cases.find(x => x.name === 'white-css-03'));
    assert.ok(page < halo && halo < card);
    const shipped = predict(storage, cases.find(x => x.name === 'shipped-full-coverage'));
    assert.ok(shipped[1] - shipped[0] <= 3, 'combined full-coverage control stays near the surface');
  }
});

test('linear-light midpoint differs from the display-space midpoint', () => {
  // Gamma-space white@50% over black would be 128, linear-light is 188.
  assert.equal(Math.round(encode(.5) * 255), 188);
  assert.equal(Math.round(decode(.5) * 255), 55);
  assert.ok(Math.abs(decode(encode(.145 ** 3)) - .145 ** 3) < 1e-12);
});
