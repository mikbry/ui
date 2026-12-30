// No test dependencies: use the showcase's installed Tailwind CLI and Chrome.
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, copyFileSync, symlinkSync, rmSync, existsSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const modules = resolve(process.env.TAILWIND_NODE_MODULES || join(root, 'examples/web-showcase/node_modules'));
const cli = join(modules, '@tailwindcss/cli/dist/index.mjs');
if (!existsSync(cli)) throw new Error('Install examples/web-showcase dependencies with npm ci, or set TAILWIND_NODE_MODULES.');
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const temp = mkdtempSync(join(tmpdir(), 'mikui-cascade-'));
const fixture = join(temp, 'examples/web-recipe-smoke');
mkdirSync(fixture, { recursive: true });
mkdirSync(join(temp, 'crates/web'), { recursive: true });
const showcase = join(temp, 'examples/web-showcase');
mkdirSync(showcase, { recursive: true });
for (const file of readdirSync(join(root, 'examples/web-showcase')).filter(file => file.endsWith('.css'))) {
  copyFileSync(join(root, 'examples/web-showcase', file), join(showcase, file));
}
// Absolute symlink exists only in the temporary fixture, never in the repository.
symlinkSync(modules, join(temp, 'node_modules'), 'dir');
copyFileSync(join(root, 'crates/web/styles.css'), join(temp, 'crates/web/styles.css'));
copyFileSync(join(here, 'cascade.html'), join(fixture, 'cascade.html'));
const input = readFileSync(join(here, 'tailwind.css'), 'utf8');
const html = readFileSync(join(here, 'cascade.html'), 'utf8');

function run(command, args) {
  const result = spawnSync(command, args, { cwd: temp, encoding: 'utf8', timeout: 60000, maxBuffer: 8 * 1024 * 1024 });
  if (result.error || result.status !== 0) {
    throw new Error(`${command} failed: ${result.error || result.signal || result.status}\n${result.stderr}`);
  }
  return result.stdout;
}

try {
  for (const mode of ['tailwind', 'showcase', 'plain', 'regressed']) {
    let css = '../../crates/web/styles.css';
    if (mode !== 'plain') {
      // Negative control reproduces the shipped ordering, without the prelude.
      let source = mode === 'regressed' ? input
        .replace('@layer theme, base, mikui-defaults, components, utilities;', '')
        .replace('@import "tailwindcss" source(none);\n@import "../../crates/web/styles.css";',
          '@import "../../crates/web/styles.css";\n@import "tailwindcss" source(none);') : input;
      if (mode === 'showcase') {
        source = '@import "../web-showcase/styles.css";\n@source "./cascade.html";\n' +
          input.slice(input.indexOf('@layer components'));
      }
      writeFileSync(join(fixture, `${mode}.css`), source);
      css = `${mode}.compiled.css`;
      run(process.execPath, [cli, '-i', join(fixture, `${mode}.css`), '-o', join(fixture, css), '--minify']);
    }
    let page = html.replace('__CSS__', css).replace('__TAILWIND__', String(mode !== 'plain'));
    // #647: pin `--radius-xl` explicitly in `tailwind`/`regressed`/`showcase`
    // (every mode that imports real Tailwind — `plain` deliberately doesn't,
    // see below). Tailwind's own default theme (`theme.css`) defines a real
    // `--radius-xl: 0.75rem` — compiled in because this very bundle's own
    // `crates/web/styles.css` writes `var(--radius-xl, 14px)` (and `.text-
    // field`'s `var(--radius-md, 8px)`), and Tailwind 4 only emits onto
    // `:root` the subset of its `@theme` scale that something in the
    // compiled output actually references — confirmed empirically: the
    // compiled `tailwind.compiled.css` carries `--radius-md`/`--radius-xl`
    // but none of `--radius-xs/-sm/-lg/-2xl/-3xl/-4xl`, the rest of that
    // same `@theme` scale. A real, defined `--radius-xl` always outranks
    // the library's own `var(--radius-xl, 14px)` fallback (which only ever
    // applies when the variable is undefined entirely), so leaving it
    // unpinned would make the Card radius/shadow assertion below
    // mode-dependent for a reason this test has no opinion about. `plain`
    // mode imports no Tailwind at all, so nothing here ever collides with
    // its fallback — leaving it unpinned keeps that fallback itself
    // under real browser coverage, not just this test's own literal.
    if (mode !== 'plain') {
      page = page.replace('<html lang="en">', '<html lang="en" style="--radius-xl: 0.875rem">');
    }
    if (mode === 'showcase') {
      // Normalize application-owned tokens so the same assertions test
      // precedence (`--radius-xl` is already set above — `globals.css`'s
      // own `calc(var(--radius) + 4px)` formula and the shadcn-parity
      // fixture's `calc(var(--radius) * 1.4)` disagree, so deriving it from
      // `--radius` here would tie this assertion to whichever formula
      // `web-showcase/globals.css` happens to use today instead of the one
      // number the Card recipe actually needs pinned).
      page = page.replace(
        'style="--radius-xl: 0.875rem"',
        'style="--card: #fff; --card-foreground: #18181b; --border: #e4e4e7; --radius: 0.5rem; --radius-xl: 0.875rem"',
      );
      // #550: these hex-literal overrides are unchanged (intentionally
      // overriding the default, not asserting it), and hex-specified
      // colors still resolve through `getComputedStyle` as `rgb(...)` on
      // this Chrome version — same expectation as before #550.
      page = page
        .replace('__BORDER_COLOR__', 'rgb(228, 228, 231)')
        .replace('__CARD_FILL__', 'rgb(255, 255, 255)')
        .replace('__CARD_FOREGROUND__', 'rgb(24, 24, 27)');
    } else {
      // #550: every other mode exercises `styles.css`'s real fallback,
      // now `mikui_style::ColorTokens::light()`'s literal `oklch(...)`
      // text — and this Chrome version's `getComputedStyle` keeps a
      // resolved color in the notation it was specified in rather than
      // down-converting it to `rgb(...)`, confirmed against this exact
      // `styles.css` in a real headless Chrome. `regressed` mode never
      // reaches this assertion (it fails earlier, at the border-survives-
      // reset check), so its substituted value here is inert either way.
      page = page
        .replace('__BORDER_COLOR__', 'oklch(0.922 0 0)')
        .replace('__CARD_FILL__', 'oklch(1 0 0)')
        .replace('__CARD_FOREGROUND__', 'oklch(0.145 0 0)');
    }
    writeFileSync(join(fixture, `${mode}.html`), page);
  }
  console.log(`Compiled fixture: ${fixture}`);
  if (!process.argv.includes('--build-only')) {
    for (const mode of ['tailwind', 'showcase', 'plain', 'regressed']) {
      const dom = run(chrome, ['--headless', '--disable-component-update', '--disable-background-networking', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
        `--user-data-dir=${join(temp, 'chrome-profile')}`, '--dump-dom', '--virtual-time-budget=10000',
        pathToFileURL(join(fixture, `${mode}.html`)).href]);
      const expected = mode === 'regressed' ? 'fail' : 'pass';
      if (!dom.includes(`data-smoke="${expected}"`) ||
          (mode === 'regressed' && !dom.includes('FAIL: Error: Card border survives base reset'))) {
        throw new Error(`${mode}: unexpected browser result\n${dom}`);
      }
      console.log(`PASS: ${mode}${mode === 'regressed' ? ' (old ordering rejected)' : ''}`);
    }
    rmSync(temp, { recursive: true, force: true });
  }
} catch (error) {
  console.error(`Fixture retained for manual browser checks: ${fixture}`);
  throw error;
}
