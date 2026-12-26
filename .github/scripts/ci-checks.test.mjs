import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { list, LIST, runLines } from './ci-checks.mjs';

test('every form of `run:` is read', () => {
  const text = [
    'jobs:', '  a:', '    steps:', '      - run: one', '      - name: x', '        run: |', '          two \\', '            more',
    '          # comment', '', '          three', '        env:', '          K: v', '  b:', '    steps:', '      - run: four',
  ].join('\n');
  assert.deepEqual(runLines(text), [['a', 'one'], ['a', 'two more'], ['a', 'three'], ['b', 'four']]);
});

test('the committed list of checks is up to date', () => {
  const committed = readFileSync(new URL(`../../${LIST}`, import.meta.url), 'utf8');
  assert.equal(committed, list(), 'run: node .github/scripts/ci-checks.mjs --write, and check the diff');
});
