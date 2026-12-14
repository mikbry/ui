import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

test('the verifier compares a selected capture against the pre-fix #706 samples', async t => {
  const root = new URL('../../../', import.meta.url);
  const target = fileURLToPath(new URL('target/', root));
  await mkdir(target, { recursive: true });
  const dir = await mkdtemp(join(target, 'focus-461-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const ref = 'fc71d809ffca950176208fe2ef78d83ee0c6d094:docs/reports/focus-border-461/measurements.json';
  await writeFile(join(dir, 'measurements.json'), execFileSync('git', ['show', ref], { cwd: root }));
  const output = execFileSync(process.execPath, ['docs/reports/focus-border-461/verify.mjs'], {
    cwd: root, encoding: 'utf8', env: { ...process.env, FOCUS_CAPTURE_OUT: dir },
  });
  assert.match(output, /webgpu-light-normal: max sampled border error 42 -> 0/);
  assert.match(output, /webgpu-dark-normal: max sampled border error 1 -> 0/);
  assert.match(output, /PASS: 40 focused border samples/);
});
