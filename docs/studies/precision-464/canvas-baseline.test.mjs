import assert from 'node:assert/strict';
import test from 'node:test';
import { loadSwiftShaderBaseline } from './canvas-baseline.mjs';

test('the #764 comparison loads the original SwiftShader bytes hashed by #778', () => {
  const { rows, sha256 } = loadSwiftShaderBaseline();
  assert.equal(sha256, 'fde3ef5a8c6227da231469990e424be18fa3c019ea25ee5d632176eedd7e5f7d');
  assert.equal(rows.length, 17);
  assert.ok(rows.every(row => row.adapter.architecture === 'swiftshader'));
});
