// Runs `button-mix.mjs` for one theme and one direction.
import { verifyMix } from './button-mix.mjs';
import { closeServer } from './measure-input-text.mjs';

const [theme, dir, ...more] = process.argv.slice(2);
if (!['light', 'dark'].includes(theme) || !['ltr', 'rtl'].includes(dir) || more.length) {
  throw new Error('give a theme (light or dark) and a direction (ltr or rtl)');
}
const faults = [];
try {
  const compared = await verifyMix(faults, theme, dir);
  for (const fault of faults) console.log(fault);
  console.log(`${compared} values compared, ${faults.length} differ`);
  if (faults.length || !compared) process.exitCode = 1;
} finally {
  closeServer();
}
