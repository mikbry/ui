// Runs `button-mix.mjs` for one theme and one direction, on every specimen or,
// with `i/n`, on the i-th of n runs of them.
import { verifyMix } from './button-mix.mjs';
import { closeServer } from './measure-input-text.mjs';

const [theme, dir, part = '1/1', ...more] = process.argv.slice(2);
const [, i, n] = (/^([1-9])\/([1-9])$/.exec(part) ?? []).map(Number);
if (!['light', 'dark'].includes(theme) || !['ltr', 'rtl'].includes(dir) || !(i <= n) || more.length) {
  throw new Error('give a theme (light or dark) and a direction (ltr or rtl), and at most a slice (i/n)');
}
const faults = [];
try {
  const compared = await verifyMix(faults, theme, dir, [i, n]);
  for (const fault of faults) console.log(fault);
  console.log(`${compared} values compared, ${faults.length} differ`);
  if (faults.length || !compared) process.exitCode = 1;
} finally {
  closeServer();
}
