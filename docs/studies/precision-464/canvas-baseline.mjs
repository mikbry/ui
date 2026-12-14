// #764 predates the transparent cases. Never compare a capture with its own output.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';

export function loadSwiftShaderBaseline() {
  const ref = 'a11084a49360a1b69e3aaee706753fc03cbe47f4:docs/studies/precision-464/canvas-results.json';
  const bytes = execFileSync('git', ['show', ref], { cwd: new URL('../../../', import.meta.url) });
  return {
    ref,
    sha256: createHash('sha256').update(bytes).digest('hex'),
    rows: JSON.parse(bytes.toString('utf8')).rows,
  };
}
