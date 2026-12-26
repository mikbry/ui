// Run each component's browser test in a separate process. CDP and the
// fixture server both own process-global resources.
import {spawnSync} from 'node:child_process';
import {existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {documented} from './viewer.mjs';

const additional = new Map([
  // Checks across several components: text, its Arabic and Hebrew fonts, the
  // authored widths, and what the pointer changes.
  ['accordion', ['accordion', 'text-line-height', 'script-fonts', 'authored-widths', 'hover-effects']],
  ['drawer', ['drawer', 'drawer-parity']],
  ['dialog', ['dialog', 'dialog-parity', 'viewer-overlays', 'modal-backdrop']],
  ['button', ['button-canvas']],
  ['alert-dialog', ['alert-dialog', 'alert-dialog-focus', 'alert-dialog-panel', 'alert-dialog-parity']],
  ['field', ['field', 'field-slider']],
  ['input', ['input', 'input-form']],
  ['code-block', ['code-block', 'code-block-reference']],
]);
for (const id of documented) {
  // Static content and links for these pages are checked in verify-viewer.
  const path = name => fileURLToPath(new URL('./verify-' + name + '.mjs', import.meta.url));
  if (['alert','aspect-ratio','badge'].includes(id) && !existsSync(path(id))) continue;
  for (const check of additional.get(id) ?? [id]) {
    const runs = check === 'message-scroller' ? [[], ['--motion']] : [[]];
    for (const args of runs) {
      const result = spawnSync(process.execPath,[path(check), ...args],{stdio:'inherit'});
      if (result.error) throw result.error;
      if (result.status !== 0) process.exit(result.status ?? 1);
    }
  }
}
