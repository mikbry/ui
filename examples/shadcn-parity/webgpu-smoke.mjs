// Zero-dependency browser smoke test for the #277 WebGPU canvas pane.
// Serves this directory over plain HTTP (so the wasm module and ES module
// imports work — `file://` cannot) and drives headless Chrome directly, same
// pattern as examples/web-recipe-smoke/check-cascade.mjs and this directory's
// own capture.mjs (`--dump-dom` to read the in-page self-check rather than
// trust a screenshot — a WebGPU canvas's pixels are not reliably readable
// from outside the page anyway: `toDataURL`/`drawImage`-based copies of a
// live WebGPU surface routinely come back blank even when the page visibly
// renders, confirmed empirically against this exact pane).
//
// Unlike capture.mjs, this does NOT pass `--disable-gpu` — that flag would
// make case 1 below fail everywhere, defeating the point.
//
// Run `./build.sh` first (pkg-canvas/ + pkg/). Usage:
//   node webgpu-smoke.mjs
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';

// Async, not `spawnSync` — this process's in-flight HTTP server (below) must
// keep answering requests while a subprocess runs; see capture.mjs's own
// note on this exact deadlock.
function run(command, args, { timeout }) {
  return new Promise((done) => {
    const child = spawn(command, args, { timeout });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (chunk) => { stdout += chunk; });
    child.stderr.on('data', (chunk) => { stderr += chunk; });
    child.on('close', (status) => done({ status, stdout, stderr }));
  });
}

const here = resolve(fileURLToPath(import.meta.url), '..');

const MIME = {
  '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.mjs': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json',
};

for (const required of ['pkg-canvas/shadcn_parity.js', 'pkg-canvas/shadcn_parity_bg.wasm']) {
  if (!existsSync(join(here, required))) {
    throw new Error(`Missing ${required} — run ./build.sh first.`);
  }
}

function chromeBinary() {
  if (process.env.CHROME_BIN) return process.env.CHROME_BIN;
  return process.platform === 'darwin'
    ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
    : 'google-chrome';
}

const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost');
    let path = decodeURIComponent(url.pathname);
    if (path === '/') path = '/webgpu.html';
    const file = join(here, path);
    if (!file.startsWith(here)) { res.writeHead(403); res.end(); return; }
    const body = await readFile(file);
    res.writeHead(200, { 'Content-Type': MIME[extname(file)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404);
    res.end('not found');
  }
});

await new Promise((done) => server.listen(0, '127.0.0.1', done));
const port = server.address().port;

// `--dump-dom` against `url`, returning its stdout. Deliberately no
// `--disable-gpu` and no `--virtual-time-budget` shorter than 10s: a real
// WebGPU adapter/device negotiation is cross-process IPC to the GPU process,
// slower than this fixture's other (pure-DOM/CSS) smoke tests' few seconds.
async function dumpDomOnce(chrome, url, { scaleFactor, windowSize, virtualTimeBudget }) {
  const userDataDir = mkdtempSync(join(tmpdir(), 'mikui-webgpu-smoke-'));
  try {
    const result = await run(chrome, [
      '--headless=new', '--no-first-run', '--no-default-browser-check',
      `--user-data-dir=${userDataDir}`,
      // Fixed across every call (not just the HiDPI pair) so the CSS
      // viewport — and therefore the canvas's logical size, since it's
      // `height: 100vh; width: 100%` — never varies for a reason other
      // than the thing each check is actually isolating.
      `--window-size=${windowSize}`,
      `--force-device-scale-factor=${scaleFactor}`,
      '--dump-dom', `--virtual-time-budget=${virtualTimeBudget}`,
      url,
    ], { timeout: 45000 });
    if (result.status !== 0) {
      throw new Error(`chrome exited ${result.status}\n${result.stderr}`);
    }
    return result.stdout;
  } finally {
    rmSync(userDataDir, { recursive: true, force: true });
  }
}

// WebGPU adapter/device negotiation is real cross-process IPC to the GPU
// process; under load (several headless Chrome instances launched back to
// back, each spinning up its own GPU process) it can occasionally take
// longer than one `--virtual-time-budget` window, leaving the page's own
// `data-smoke` unset (`#result` still reads "RUNNING") even though nothing
// is actually wrong — confirmed empirically: a run that hits this and a
// plain re-run of the same check both pass given more time. Retry with a
// larger budget rather than either flaking or papering over it with one
// large fixed budget that slows every *normal* run down.
async function dumpDom(chrome, url, { scaleFactor = 1, windowSize = '1280,800' } = {}) {
  const budgets = [10000, 20000, 30000];
  let last;
  for (const virtualTimeBudget of budgets) {
    last = await dumpDomOnce(chrome, url, { scaleFactor, windowSize, virtualTimeBudget });
    if (smokeState(last) !== null) {
      return last;
    }
  }
  return last;
}

function smokeState(dom) {
  const match = dom.match(/data-smoke="([a-z]+)"/);
  return match?.[1] ?? null;
}

function canvasSize(dom) {
  const match = dom.match(/<canvas id="mikui-canvas"[^>]*\bwidth="(\d+)"[^>]*\bheight="(\d+)"/);
  return match ? { width: Number(match[1]), height: Number(match[2]) } : null;
}

// `name` is the exact HTML attribute name — JS `dataset.fooBar` reflects as
// `data-foo-bar` (kebab-case), not `data-fooBar`; pass it already converted.
function dataAttr(dom, name) {
  const match = dom.match(new RegExp(`data-${name}="([^"]*)"`));
  return match?.[1] ?? null;
}

try {
  const chrome = chromeBinary();
  const chromeVersion = execFileSync(chrome, ['--version'], { encoding: 'utf8' }).trim();
  console.log(`Using ${chromeVersion}`);
  const base = `http://127.0.0.1:${port}/webgpu.html`;

  // 1. WebGPU available (the default on a real/modern Chrome): mounts and
  // renders — `data-smoke="pass"` — with a real backing-store size.
  {
    const dom = await dumpDom(chrome, base);
    const state = smokeState(dom);
    if (state !== 'pass') {
      throw new Error(`expected data-smoke="pass" with WebGPU available, got ${state ?? '(none)'}\n${dom}`);
    }
    const size = canvasSize(dom);
    if (!size || size.width <= 0 || size.height <= 0) {
      throw new Error(`canvas has no positive backing-store size: ${JSON.stringify(size)}`);
    }
    console.log(`PASS: WebGPU available (canvas ${size.width}x${size.height})`);

    // #374: component text must route through a registered Slug font, not
    // stay on `BitmapTextSystem`'s 5x7 bitmap cells — this is the
    // runtime-mount half of the font fix (does it actually negotiate a
    // WebGPU device with the Slug coverage pipeline and render without
    // crashing); the exact glyph-count/no-leftover-bitmap-text assertions
    // live in `examples/shadcn-parity`'s host-side
    // `canvas_walker_lays_out_the_footer_buttons_side_by_side_with_a_bounded_scroll_area`
    // test instead, since a WebGPU canvas's pixels aren't a reliable way to
    // tell "real glyph" from "blocky bitmap" from outside the page.
    //
    // `has-slug-font` alone only proves a `FontId` was *selected* — true
    // the instant `canvas_start` passes one, before a single frame has
    // drawn. `last-frame-slug-bytes` (> 0) is the stronger check: the most
    // recent `EmbeddedRenderer::render_into` call actually allocated GPU
    // buffer bytes for at least one real Slug glyph, so the font's effect
    // reached the GPU, not just that `mount` was told to use one.
    const hasSlugFont = dataAttr(dom, 'has-slug-font');
    if (hasSlugFont !== 'true') {
      throw new Error(`expected a Slug font to be registered and selected (#374), got data-has-slug-font="${hasSlugFont}"\n${dom}`);
    }
    const lastFrameSlugBytes = Number(dataAttr(dom, 'last-frame-slug-bytes'));
    if (!Number.isFinite(lastFrameSlugBytes) || lastFrameSlugBytes <= 0) {
      throw new Error(`expected the mounted frame to have drawn at least one real Slug glyph (#374), got data-last-frame-slug-bytes="${dataAttr(dom, 'last-frame-slug-bytes')}"\n${dom}`);
    }
    console.log(`PASS: canvas pane text routes through a registered Slug font, not BitmapTextSystem (${lastFrameSlugBytes} Slug-lane GPU bytes this frame)`);
  }

  // 2. WebGPU unavailable — the page's own `?simulateUnsupportedWebgpu=1`
  // deterministic override (see webgpu.html's own comment on why this is a
  // query param rather than a Chrome flag or a CDP init script): the
  // fallback message shows and the page reports `data-smoke="unsupported"`,
  // never a blank canvas or an uncaught error.
  {
    const dom = await dumpDom(chrome, `${base}?simulateUnsupportedWebgpu=1`);
    const state = smokeState(dom);
    if (state !== 'unsupported') {
      throw new Error(`expected data-smoke="unsupported" with WebGPU disabled, got ${state ?? '(none)'}\n${dom}`);
    }
    if (!dom.includes('WebGPU is not available in this browser')) {
      throw new Error(`fallback message did not render into the DOM\n${dom}`);
    }
    console.log('PASS: unsupported-WebGPU fallback');
  }

  // 3. HiDPI: the "available" check again at deviceScaleFactor 2 — the
  // canvas backing store must scale with it (resize/HiDPI half of #277's
  // acceptance criteria), not stay pinned at the 1x size.
  {
    const dom1x = await dumpDom(chrome, base, { scaleFactor: 1 });
    const dom2x = await dumpDom(chrome, base, { scaleFactor: 2 });
    const state2x = smokeState(dom2x);
    if (state2x !== 'pass') {
      throw new Error(`expected data-smoke="pass" at deviceScaleFactor 2, got ${state2x ?? '(none)'}\n${dom2x}`);
    }
    const size1x = canvasSize(dom1x);
    const size2x = canvasSize(dom2x);
    if (!size1x || !size2x || size2x.width <= size1x.width || size2x.height <= size1x.height) {
      throw new Error(
        `canvas backing store did not scale with devicePixelRatio: 1x=${JSON.stringify(size1x)} 2x=${JSON.stringify(size2x)}`,
      );
    }
    console.log(`PASS: HiDPI backing store scales (1x ${size1x.width}x${size1x.height} -> 2x ${size2x.width}x${size2x.height})`);
  }

  // 4. Pointer-input edge cases (`?testInput=1`, see webgpu.html's own
  // comment on why `debug_is_armed()` is the assertable signal here rather
  // than a screenshot): a tap with no preceding `pointermove` still arms
  // correctly, and a non-primary-button press never arms anything.
  {
    const dom = await dumpDom(chrome, `${base}?testInput=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testInput=1 run did not mount cleanly\n${dom}`);
    }
    const tapWithoutMove = dataAttr(dom, 'tap-without-move-armed');
    if (tapWithoutMove !== 'true') {
      throw new Error(`expected a tap with no preceding pointermove to arm, got data-tap-without-move-armed="${tapWithoutMove}"\n${dom}`);
    }
    const rightClick = dataAttr(dom, 'right-click-armed');
    if (rightClick !== 'false') {
      throw new Error(`expected a non-primary-button press to never arm, got data-right-click-armed="${rightClick}"\n${dom}`);
    }
    console.log('PASS: pointer-input edge cases (tap without prior move, primary-button-only activation)');
  }

  // 5. Page-level scroll reachability regression (#374 review round 3), at
  // this suite's *original* short --window-size (kept deliberately — see
  // the comment on check 6 below for why that size can no longer also
  // host a wheel-reachability check against the *inner* ScrollArea
  // directly). Review round 2 only fixed the inner `scroll_area()`'s own
  // collapsed *height* (`shrink-0`) — at this window, its content still
  // rendered entirely below the visible 1265x413 canvas with nothing able
  // to reach it, since a `<canvas>` has no scroll chrome of its own.
  // `canvas_fixture()`'s own outer `ScrollArea` (review round 3) fixes
  // that: this dispatches the exact same `?testWheel=full` mechanism
  // check 6 below uses against the inner area, but at this shorter
  // window, where the dispatch point can only land inside the *outer*
  // page-level area (the inner one's origin sits well past y=413
  // regardless of viewport — see check 6's own comment). A nonzero
  // `debug_scroll_offset_sum()` here is only possible if *something* is
  // now scrollable at this window — on `main` before this fix, nothing
  // was (the page had no ScrollArea covering this point at all).
  {
    const dom = await dumpDom(chrome, `${base}?testWheel=full`, { windowSize: '1280,500' });
    if (smokeState(dom) !== 'pass') {
      throw new Error(`short-window run did not mount cleanly\n${dom}`);
    }
    const offset = Number(dataAttr(dom, 'wheel-offset'));
    if (!(offset > 0)) {
      throw new Error(`expected the canvas pane's own page-level scroll to be reachable even at a 1280x500 window (#374 review round 3), got data-wheel-offset="${dataAttr(dom, 'wheel-offset')}"\n${dom}`);
    }
    console.log(`PASS: page-level scroll reaches below-the-fold content (offset ${offset}px) even at a short 1280x500 window`);
  }

  // 6. `DOM_DELTA_PAGE` wheel regression (`?testWheel=…`, see webgpu.html's
  // own comment): a zero deltaY must scroll nothing, and a fractional
  // deltaY must scroll proportionally, never jump a full page. Each value
  // is its own page load (the offset isn't reset mid-page) at a short
  // --window-size so the fixture's ScrollArea actually overflows — a prior
  // version of this conversion used `f64::signum()` to round up to whole
  // pages, which returns `1.0` (never `0.0`) for a `0.0` input and rounded
  // every nonzero delta up to a full page regardless of magnitude.
  //
  // `1280,690` (not the shorter 1280,500 check 5 above uses): this check
  // is about the *inner* `scroll_area()` box specifically — the
  // deltaY-to-pixels conversion itself, which needs to land on that exact
  // ScrollArea to measure (its own `viewport_height` feeds
  // `DOM_DELTA_PAGE`'s conversion) — not just "is something scrollable"
  // the way check 5 above is. Reaching the inner area's own origin
  // directly (rather than needing check 5's page-level scroll first)
  // needs a materially taller window: this column's ~424px of
  // unshrinkable content above it (card, button row, input row) places
  // that origin at y≈424 regardless of viewport, since none of those
  // siblings ever move or shrink; `shrink-0` doesn't change that. 1280,690
  // (1265x603 logical canvas) is the shortest window at which that origin
  // still falls inside the viewport without needing to scroll the outer
  // page first, confirmed empirically against the real DOM reference pane
  // too (it needs comparably as much space before reaching its own
  // `.scroll-area`, verified via a manual screenshot at this same window
  // size). `examples/shadcn-parity`'s own host-side
  // `canvas_walker_lays_out_the_footer_buttons_side_by_side_with_a_bounded_scroll_area`
  // test pins this exact window's resulting canvas size (1265x603) and
  // dispatch point — update both there and here together if the layout
  // moves it again.
  {
    const narrow = { windowSize: '1280,690' };
    const zeroDom = await dumpDom(chrome, `${base}?testWheel=zero`, narrow);
    const quarterDom = await dumpDom(chrome, `${base}?testWheel=quarter`, narrow);
    const fullDom = await dumpDom(chrome, `${base}?testWheel=full`, narrow);
    for (const [label, dom] of [['zero', zeroDom], ['quarter', quarterDom], ['full', fullDom]]) {
      if (smokeState(dom) !== 'pass') {
        throw new Error(`?testWheel=${label} run did not mount cleanly\n${dom}`);
      }
    }
    const zeroOffset = Number(dataAttr(zeroDom, 'wheel-offset'));
    const quarterOffset = Number(dataAttr(quarterDom, 'wheel-offset'));
    const fullOffset = Number(dataAttr(fullDom, 'wheel-offset'));
    if (zeroOffset !== 0) {
      throw new Error(`a zero-deltaY page-mode wheel event must not scroll, got offset ${zeroOffset}`);
    }
    if (!(quarterOffset > 0)) {
      throw new Error(`a fractional-deltaY page-mode wheel event must scroll something, got offset ${quarterOffset}`);
    }
    if (!(quarterOffset < fullOffset)) {
      throw new Error(
        `a quarter-page deltaY must scroll less than a full-page deltaY, got quarter=${quarterOffset} full=${fullOffset} (a prior bug rounded both up to the same full-page jump)`,
      );
    }
    console.log(`PASS: DOM_DELTA_PAGE wheel scroll (zero=${zeroOffset} quarter=${quarterOffset} full=${fullOffset})`);
  }

  console.log('\nAll webgpu-smoke checks passed.');
} finally {
  server.close();
}
