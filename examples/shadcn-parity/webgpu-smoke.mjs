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
import { existsSync, readFileSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';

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

// #411: extra Chrome flags, space-separated, appended to every launch below.
// CI needs two things this way rather than hardcoded here: `--no-sandbox`
// (a container/root-less runner's sandbox often rejects Chrome's own
// default — same rationale as capture.mjs/compare-computed-styles.mjs), and
// a software-Vulkan WebGPU path on a runner with no real GPU (`--use-angle=
// vulkan --enable-features=Vulkan --disable-vulkan-surface --enable-unsafe-
// webgpu`, Chrome's own documented headless-WebGPU recipe — falls back to
// its bundled SwiftShader Vulkan implementation when no hardware adapter is
// present). Tune ci.yml without touching this file.
const EXTRA_CHROME_ARGS = (process.env.CHROME_EXTRA_ARGS ?? '').split(/\s+/).filter(Boolean);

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

// Loads `url` in headless Chrome and returns `document.documentElement.
// outerHTML` (wrapped with a `<!DOCTYPE html>` line, matching `--dump-dom`'s
// own output shape) once the page reaches a terminal `data-smoke` state —
// polled over a real CDP (Chrome DevTools Protocol) WebSocket connection on
// a real `setTimeout` interval, not via `--virtual-time-budget`/`--timeout`.
//
// #411 PR review caught a real bug in an earlier revision that used those
// two flags instead: per Chrome's own docs (developer.chrome.com/docs/
// automation-and-testing/headless-cli), `--virtual-time-budget` is a timer
// *fast-forward* ("make the page believe that the time actually goes by"
// while running "as fast as possible") — it speeds through `setTimeout`/
// `setInterval`-bound code, it does not make Chrome block in real
// wall-clock time for anything, including a pending native async op like a
// cross-process GPU adapter request. `--timeout` looked like the real-time
// alternative ("the maximum wait time... after which the page's content is
// captured... even if the page is still loading") but is only a ceiling on
// the *initial navigation*, not a floor that extends a wait for arbitrary
// post-load async JS — pairing it with `--virtual-time-budget` still did
// not give the GPU adapter request any more real time than before (both
// retries exhausted in ~1.5 *real* seconds either way). Neither flag can
// do what this needs; only driving the page over CDP, from outside the
// page's own virtual-time-governed event loop, actually can.
function readDevToolsPort(userDataDir) {
  const file = join(userDataDir, 'DevToolsActivePort');
  if (!existsSync(file)) return null;
  const port = Number(readFileSync(file, 'utf8').split('\n', 1)[0]);
  return Number.isFinite(port) && port > 0 ? port : null;
}

function raceTimeout(promise, ms, message) {
  let timer;
  const timeout = new Promise((_resolve, reject) => {
    timer = setTimeout(() => reject(new Error(message)), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

async function waitForDevToolsPort(userDataDir, deadline) {
  while (Date.now() < deadline) {
    const port = readDevToolsPort(userDataDir);
    if (port !== null) return port;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error('Chrome never wrote DevToolsActivePort — did it start at all?');
}

// Minimal CDP client: one WebSocket, JSON-RPC-shaped `{id, method, params}`
// requests correlated to `{id, result|error}` responses. Node 22's global
// `WebSocket` needs no dependency for this.
class CdpClient {
  #ws; #nextId = 1; #pending = new Map();
  constructor(ws) {
    this.#ws = ws;
    ws.addEventListener('message', (event) => {
      const msg = JSON.parse(event.data);
      const pending = this.#pending.get(msg.id);
      if (!pending) return;
      this.#pending.delete(msg.id);
      if (msg.error) pending.reject(new Error(msg.error.message));
      else pending.resolve(msg.result);
    });
  }
  send(method, params = {}) {
    const id = this.#nextId++;
    return new Promise((resolve, reject) => {
      this.#pending.set(id, { resolve, reject });
      this.#ws.send(JSON.stringify({ id, method, params }));
    });
  }
  close() {
    this.#ws.close();
  }
}

async function connectCdp(port) {
  const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const page = list.find((target) => target.type === 'page');
  if (!page) throw new Error(`no page target in Chrome's /json/list: ${JSON.stringify(list)}`);
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener('open', resolve, { once: true });
    ws.addEventListener('error', () => reject(new Error('CDP WebSocket error')), { once: true });
  });
  return new CdpClient(ws);
}

async function evaluate(cdp, expression) {
  const { result, exceptionDetails } = await cdp.send('Runtime.evaluate', { expression, returnByValue: true });
  if (exceptionDetails) {
    // `exceptionDetails.text` alone is often just the generic "Uncaught"
    // — the real detail (if any) is on the exception's own RemoteObject.
    const detail = exceptionDetails.exception?.description ?? exceptionDetails.exception?.value;
    throw new Error(detail ? `${exceptionDetails.text}: ${detail}` : exceptionDetails.text);
  }
  return result.value;
}

// Real wall-clock deadline for the page to reach a terminal `data-smoke`
// state. Overridable for a slower CI runner without touching this file.
const REAL_WAIT_MS = Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);
// Once `data-smoke` goes terminal, every `?test*=1` scenario's own dataset
// write happens strictly after it in the same top-level script (confirmed
// against webgpu.html: its only async waits past that point are plain
// `setTimeout(resolve, 0)` microtask yields, no real I/O or animation-
// frame/settle polling) — this margin is generous cover for those, not a
// guess at a slow operation.
const SETTLE_MS = 500;

async function dumpDomOnce(chrome, url, { scaleFactor, windowSize, exercise }) {
  const userDataDir = mkdtempSync(join(tmpdir(), 'mikui-webgpu-smoke-'));
  let stderr = '';
  const child = spawn(chrome, [
    '--headless=new', '--no-first-run', '--no-default-browser-check',
    `--user-data-dir=${userDataDir}`,
    // Fixed across every call (not just the HiDPI pair) so the CSS
    // viewport — and therefore the canvas's initial logical size, since
    // it's `min-height: 100vh; width: 100%` (#374 review round 5: the
    // canvas can grow taller than this floor on its own once mounted) —
    // never varies for a reason other than the thing each check is
    // actually isolating.
    `--window-size=${windowSize}`,
    `--force-device-scale-factor=${scaleFactor}`,
    '--remote-debugging-port=0', '--remote-allow-origins=*',
    ...EXTRA_CHROME_ARGS,
    url,
  ]);
  child.stderr.on('data', (chunk) => { stderr += chunk; });
  const started = Date.now();
  const deadline = started + REAL_WAIT_MS;
  let cdp;
  try {
    const port = await raceTimeout(
      waitForDevToolsPort(userDataDir, deadline), 10000,
      'Chrome never wrote DevToolsActivePort within 10s',
    );
    cdp = await raceTimeout(connectCdp(port), 10000, 'could not open a CDP WebSocket to Chrome within 10s');
    let state = null;
    let lastPollError = null;
    while (Date.now() < deadline) {
      try {
        state = await raceTimeout(
          evaluate(cdp, "document.documentElement.getAttribute('data-smoke')"), 5000,
          'Runtime.evaluate (data-smoke poll) timed out',
        );
        lastPollError = null;
      } catch (err) {
        // A poll landing mid-navigation (Chrome tearing down the initial
        // `about:blank` execution context to replace it with the real
        // page's) throws here — confirmed on CI, within ~250ms of Chrome
        // starting, far too early for the real page to have loaded yet.
        // Transient, not fatal: the real deadline below still bounds how
        // long this can go on, same as an ordinary `state === null` tick.
        lastPollError = err;
        state = null;
      }
      if (state !== null) break;
      await new Promise((r) => setTimeout(r, 150));
    }
    if (state === null && lastPollError) {
      stderr += `\n(last data-smoke poll attempt threw: ${lastPollError.message})`;
    }
    if (state !== null) {
      await new Promise((r) => setTimeout(r, SETTLE_MS));
    }
    if (state === 'pass' && exercise) await exercise(cdp);
    const outerHTML = await raceTimeout(
      evaluate(cdp, 'document.documentElement.outerHTML'), 5000,
      'Runtime.evaluate (outerHTML) timed out',
    );
    return { dom: `<!DOCTYPE html>\n${outerHTML}`, elapsedMs: Date.now() - started, state, stderr };
  } finally {
    cdp?.close();
    // `child.kill()` only sends the signal to the main Chrome process —
    // its own renderer/GPU subprocesses are *separate* OS processes
    // (Chrome's multi-process model) that can still be tearing down and
    // writing into `userDataDir` briefly even after the main process's
    // own `exit` event fires, confirmed on CI (Linux): `ENOTEMPTY` on
    // `Default/` right after waiting for that event. Wait for it anyway
    // (bounded, with a SIGKILL escalation) since it's necessary, just not
    // sufficient — the retry loop below covers the rest.
    if (child.exitCode === null && child.signalCode === null) {
      child.kill();
      await new Promise((resolveExit) => {
        const forceKill = setTimeout(() => child.kill('SIGKILL'), 3000);
        child.once('exit', () => { clearTimeout(forceKill); resolveExit(); });
      });
    }
    for (let attempt = 1; ; attempt++) {
      try {
        rmSync(userDataDir, { recursive: true, force: true });
        break;
      } catch (err) {
        if ((err.code !== 'ENOTEMPTY' && err.code !== 'EBUSY') || attempt >= 10) throw err;
        await new Promise((r) => setTimeout(r, 200));
      }
    }
  }
}

async function dumpDom(chrome, url, { scaleFactor = 1, windowSize = '1280,800', exercise } = {}) {
  const { dom, elapsedMs, state, stderr } = await dumpDomOnce(chrome, url, { scaleFactor, windowSize, exercise });
  // Printed on every call, not just a failure — the whole point of the
  // real-time CDP wait this replaced `--virtual-time-budget`/`--timeout`
  // with (see this function's own history) is that the page gets real
  // wall-clock time for GPU/adapter negotiation; a real elapsed-ms number
  // here is the proof that happened, not just a green checkmark.
  console.log(`  (real wait: ${elapsedMs}ms, data-smoke=${state ?? '(none)'})`);
  if (state === null) {
    // A genuine GPU-process/Vulkan-adapter problem shows its own
    // diagnostic (and the real elapsed time above, proving this was
    // actually waited out rather than raced past) instead of just
    // "(none)" from the DOM's missing attribute.
    console.error(`--- real wait exhausted after ${elapsedMs}ms, data-smoke never set ---\nurl: ${url}${stderr ? `\nchrome stderr:\n${stderr}` : ''}`);
  }
  return dom;
}

function smokeState(dom) {
  const match = dom.match(/data-smoke="([a-z]+)"/);
  return match?.[1] ?? null;
}

function canvasSize(dom) {
  // Anchored on `\s` before each attribute name, not `\b` — `\bheight="`
  // also matches the tail of `data-content-height="…"` (a `-`→`h`
  // transition is a word boundary too), which is also on this element
  // (#518) and can appear after the real `height=` in attribute order,
  // so a greedy `[^>]*\bheight="` here can pick up its CSS-px value
  // instead of the real, dpr-scaled HTML attribute. Confirmed by raw
  // `outerHTML` inspection: `width="2560" height="1932" … data-content-
  // height="966"` — the real attribute was always correct.
  const tag = dom.match(/<canvas id="mikui-canvas"[^>]*>/)?.[0];
  const width = tag?.match(/\swidth="(\d+)"/);
  const height = tag?.match(/\sheight="(\d+)"/);
  return width && height ? { width: Number(width[1]), height: Number(height[1]) } : null;
}

// The pixel value of an inline `style="height: …px"` CanvasApp::
// rebuild_and_render wrote onto `#mikui-canvas` (#374 review round 5) —
// `null` if no such write ever happened, which is itself a meaningful
// signal: a `canvasSize(dom).height` taller than the viewport proves
// nothing on its own if it's an artifact of the canvas's own CSS
// replaced-element auto-height algorithm (confirmed empirically: that
// algorithm settles on the browser's unrelated default 300x150 canvas
// ratio with no definite CSS height to anchor it) rather than this
// write actually having fired.
function canvasStyleHeightPx(dom) {
  const match = dom.match(/<canvas id="mikui-canvas"[^>]*\bstyle="[^"]*height:\s*([\d.]+)px/);
  return match ? Number(match[1]) : null;
}

// `name` is the exact HTML attribute name — JS `dataset.fooBar` reflects as
// `data-foo-bar` (kebab-case), not `data-fooBar`; pass it already converted.
function dataAttr(dom, name) {
  const match = dom.match(new RegExp(`data-${name}="([^"]*)"`));
  return match?.[1] ?? null;
}

// #484 review round 3: `"r,g,b,a"` (each `0.0..=1.0`) from
// `debug_background_color()` (test-only, see
// `mikui_web::canvas::CanvasHandle::debug_background_color`) -- the active
// theme's own canvas clear color, read back deterministically instead of
// unreliable WebGPU pixel readback (same rationale as this file's other
// `debug_*` reads). shadcn's real dark/light surface tokens aren't anywhere
// near the midpoint (dark's average channel ~0.04, light's ~0.98 --
// `examples/shadcn-parity/src/lib.rs`'s `dark_theme`/`light_theme`), so a
// plain 0.5 threshold on the average of r/g/b safely tells them apart
// without this file hardcoding either exact value.
function canvasBackgroundIsDark(dom) {
  const raw = dataAttr(dom, 'canvas-background-color');
  if (!raw) return null;
  const [r, g, b] = raw.split(',').map(Number);
  return (r + g + b) / 3 < 0.5;
}

// #518: the inline `style="top: …px; bottom: auto"` webgpu.html's own
// `positionResultFromContentHeight` writes onto `#result` from
// `#mikui-canvas`'s `data-content-height` attribute (CanvasApp::
// rebuild_and_render's write) — `null` if that script never got far
// enough to write it (mount never resolved, or WebGPU unsupported), in
// which case `#result` stays at the CSS fallback `bottom: 0` with no
// inline `top` at all.
function resultTopPx(dom) {
  const match = dom.match(/<pre id="result"[^>]*\bstyle="[^"]*top:\s*([\d.]+)px/);
  return match ? Number(match[1]) : null;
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

  // 5. Canvas-grows-to-content regression (#374 review round 5), at this
  // suite's *original* short --window-size (kept deliberately — see the
  // comment on check 6 below for why that size can no longer also host a
  // wheel-reachability check against the ScrollArea directly). Earlier
  // rounds tried to make a too-short canvas's below-the-fold content
  // independently *scrollable* (rounds 2-4) — round 5 abandons that in
  // favor of growing the `<canvas>` element itself to its mounted
  // content's natural height, the same way the DOM/shadcn panes' own
  // normal-flow content already grows past a short viewport with no
  // scroll emulation needed at all. Before this fix, the canvas pane's
  // own backing-store box stayed pinned to the 500px viewport regardless
  // of how much content it held.
  {
    const dom = await dumpDom(chrome, base, { windowSize: '1280,500' });
    if (smokeState(dom) !== 'pass') {
      throw new Error(`short-window run did not mount cleanly\n${dom}`);
    }
    // Require the actual inline-style write, not just a backing-store
    // size taller than 500 — that alone doesn't rule out the canvas's own
    // CSS replaced-element auto-height algorithm (see `canvasStyleHeightPx`'s
    // own doc comment) producing a taller-than-500 result on its own,
    // with the real content-driven write never actually having fired.
    const styleHeight = canvasStyleHeightPx(dom);
    if (styleHeight === null) {
      throw new Error(`expected CanvasApp::rebuild_and_render to have written an inline style="height: …px" onto #mikui-canvas once its mounted content needed more room than a 500px viewport (#374 review round 5), got none\n${dom}`);
    }
    const size = canvasSize(dom);
    if (!size || Math.abs(size.height - styleHeight) > 1) {
      throw new Error(`expected the canvas's own backing-store height to match the ${styleHeight}px it was just grown to, got ${JSON.stringify(size)}\n${dom}`);
    }
    if (styleHeight <= 500) {
      throw new Error(`expected the written height to actually exceed the 500px viewport, got ${styleHeight}px\n${dom}`);
    }
    console.log(`PASS: canvas grows to its content's natural height (wrote style="height: ${styleHeight}px", backing store matches) even at a short 1280x500 window`);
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
  // is about the `scroll_area()` box specifically — the deltaY-to-pixels
  // conversion itself, which needs to land on that exact ScrollArea to
  // measure (its own `viewport_height` feeds `DOM_DELTA_PAGE`'s
  // conversion), with its origin comfortably reachable at this window
  // size rather than needing the canvas to grow much further (check 5
  // above covers that growth separately). This column's ~424px of
  // unshrinkable content above it (card, button row, input row) places
  // that origin at y≈424 regardless of viewport, since none of those
  // siblings ever move or shrink; `shrink-0` doesn't change that.
  // `examples/shadcn-parity`'s own host-side
  // `canvas_walker_lays_out_the_footer_buttons_side_by_side_with_a_bounded_scroll_area`
  // test confirms, at a pure-Rust walk with no DOM involved, that a
  // 1265x603 viewport already reaches that origin with no growth needed
  // at all — in the real browser this same 690px window's canvas still
  // grows a little further, from 603px to this fixture's ~616px natural
  // height (#374 review round 5), but the dispatch point below is
  // computed from the canvas's own rect height at dispatch time
  // (post-growth), so it lands inside the box either way. Update the
  // host-side test's own pinned numbers together with this file's if the
  // layout moves either one again.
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

  // 7. Wheel-event ownership (`?testWheelConsumption=1`, #374 review round
  // 5): since the canvas now covers the whole page (check 5 grows it to
  // its content's natural height, so there's no page-level scroll chrome
  // *outside* it any more), the `wheel` listener must not call
  // `preventDefault()` unconditionally — only when a `ScrollArea` under
  // the cursor actually consumed the scroll — or the browser's own native
  // page scroll (this fixture's only way to reach below-the-fold content)
  // would never fire for a wheel event dispatched anywhere over the
  // canvas. At the default window size (tall enough that the ScrollArea's
  // own origin is reachable with no growth needed, per check 6 above): a
  // wheel event over the card must fall through (not prevented), and one
  // over the ScrollArea (which still has somewhere to scroll to) must be
  // claimed (prevented).
  {
    const dom = await dumpDom(chrome, `${base}?testWheelConsumption=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testWheelConsumption=1 run did not mount cleanly\n${dom}`);
    }
    const overCard = dataAttr(dom, 'wheel-over-card-not-prevented');
    if (overCard !== 'true') {
      throw new Error(`expected a wheel event over the card (not over any ScrollArea) to fall through to native page scroll, got data-wheel-over-card-not-prevented="${overCard}"\n${dom}`);
    }
    const overScrollArea = dataAttr(dom, 'wheel-over-scroll-area-prevented');
    if (overScrollArea !== 'true') {
      throw new Error(`expected a wheel event over the ScrollArea (which still has somewhere to scroll to) to be claimed, got data-wheel-over-scroll-area-prevented="${overScrollArea}"\n${dom}`);
    }
    console.log('PASS: wheel events over the card fall through to page scroll, wheel events over the ScrollArea are claimed');
  }

  // 8. Keyboard Tab-focus traversal (`?testTab=1`, #391, see webgpu.html's
  // own comment): a single `keydown` Tab dispatched straight at the canvas
  // must reach `CanvasApp::on_key_down` -> `apply_tab_press` and set a real
  // `focused_node` — `debug_focused_node_is_some()` is the synchronous,
  // reliable signal for this, same rationale as check 4's `debug_is_armed()`
  // (a WebGPU canvas's own pixels aren't reliably readable from outside the
  // page). This proves the keyboard-focus signal that feeds the internal
  // `focus_ring_color` rendering (#388) is actually live end-to-end in a
  // real browser, not just that the Rust code compiles and its pure-logic
  // unit tests pass.
  {
    const dom = await dumpDom(chrome, `${base}?testTab=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testTab=1 run did not mount cleanly\n${dom}`);
    }
    const focusedNodeIsSome = dataAttr(dom, 'tab-focused-node-is-some');
    if (focusedNodeIsSome !== 'true') {
      throw new Error(`expected a single Tab keydown to set a real focused_node, got data-tab-focused-node-is-some="${focusedNodeIsSome}"\n${dom}`);
    }
    console.log('PASS: a Tab keydown sets a real keyboard-focus node end-to-end');
  }

  // 9. Focus indicator on first Tab-in (`?testFocusIn=1`, #423 review, see
  // webgpu.html's own comment): `canvas.focus()` alone, with no keydown
  // dispatched at all, simulates DOM focus arriving via the browser's own
  // default Tab action from elsewhere on the page — the exact case that
  // previously left `focused_node` (and so the internal ring) unset until
  // the *next* keypress. A `true` here proves `CanvasApp::on_canvas_focus`
  // initializes it on arrival by itself.
  {
    const dom = await dumpDom(chrome, `${base}?testFocusIn=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testFocusIn=1 run did not mount cleanly\n${dom}`);
    }
    const focusInNodeIsSome = dataAttr(dom, 'focus-in-node-is-some');
    if (focusInNodeIsSome !== 'true') {
      throw new Error(`expected canvas.focus() alone (no keydown) to set a real focused_node, got data-focus-in-node-is-some="${focusInNodeIsSome}"\n${dom}`);
    }
    console.log('PASS: DOM focus landing on the canvas alone sets a real keyboard-focus node, before any keydown');
  }

  // 10. No keyboard trap at the Tab cycle's boundary (`?testTabEscape=1`,
  // #423 review, stop count updated by #495, then again by #672 round
  // 4 — see webgpu.html's own `REAL_TAB_STOP_COUNT` comment): this
  // fixture's canvas pane's real Tab-stop count grew again once
  // Collapsible/Accordion triggers joined Tab order this round, so
  // webgpu.html measures it into a shared constant rather than this
  // file hand-counting it a second time. A fresh `canvas.focus()` lands
  // on the first (per check 9); `REAL_TAB_STOP_COUNT - 1` more forward
  // Tabs then walk every remaining stop to the cycle's end, and the
  // next Tab past that must not wrap back to the first —
  // `apply_tab_press` must decline to consume that Tab (no
  // `event.prevent_default()`), so a real browser's own default Tab
  // action can move focus off the canvas instead of cycling forever.
  // `dispatchEvent`'s own return value (`true` unless `preventDefault()`
  // was called) is the synchronous signal for this, same technique
  // check 7 already uses for wheel-event consumption.
  {
    const dom = await dumpDom(chrome, `${base}?testTabEscape=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testTabEscape=1 run did not mount cleanly\n${dom}`);
    }
    const consumedWithinCycle = dataAttr(dom, 'tab-escape-consumed-within-cycle');
    if (consumedWithinCycle !== 'true') {
      throw new Error(`expected every Tab still within the cycle to be consumed, got data-tab-escape-consumed-within-cycle="${consumedWithinCycle}"\n${dom}`);
    }
    const notConsumedPastLastStop = dataAttr(dom, 'tab-escape-not-consumed-past-last-stop');
    if (notConsumedPastLastStop !== 'true') {
      throw new Error(`expected Tab past the last stop to leave the canvas -- got data-tab-escape-not-consumed-past-last-stop="${notConsumedPastLastStop}" (a keyboard trap)\n${dom}`);
    }
    console.log('PASS: Tab past the last focusable stop is left alone instead of wrapping -- no keyboard trap');
  }

  // 11. Backward Tab-in lands on the last stop, not the first
  // (`?testTabInBackward=1`, #423 review round 2, see webgpu.html's own
  // comment): `CanvasApp::on_canvas_focus` must read the arriving
  // `FocusEvent`'s `related_target` to tell a forward Tab-in from a
  // backward Shift+Tab-in — a `FocusEvent` carries no Shift-key state of
  // its own. A single Shift+Tab after that arrival being *consumed*
  // (`dispatchEvent` returning `false`) is only possible if it actually
  // landed on the last of this fixture's real Tab stops (see
  // webgpu.html's own `REAL_TAB_STOP_COUNT` comment), not the first.
  {
    const dom = await dumpDom(chrome, `${base}?testTabInBackward=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testTabInBackward=1 run did not mount cleanly\n${dom}`);
    }
    const consumed = dataAttr(dom, 'tab-in-backward-consumed');
    if (consumed !== 'true') {
      throw new Error(`expected a backward Tab-in to land on the last Tab stop (so the following Shift+Tab is still mid-cycle and gets consumed), got data-tab-in-backward-consumed="${consumed}" -- on_canvas_focus likely landed on the first stop instead\n${dom}`);
    }
    console.log('PASS: a backward Tab-in (relatedTarget after the canvas) lands on the last Tab stop, not the first');
  }

  // 12. Tabbing out past the last stop and back in lands on the *first*
  // stop again, not the last (`?testTabOutAndBackIn=1`, #423 review round
  // 3 -- see webgpu.html's own comment for why this is a known,
  // deliberate gap rather than a bug: a null `related_target` isn't
  // unique to an OS-level window-switch-and-back, it's also exactly what
  // escaping past the last stop and tabbing back in produces whenever the
  // canvas is its document's only/first Tab stop -- a round-3 fix attempt
  // that stashed and restored the last-focused node on exactly this
  // signal was reverted after this check (added first, to prove the
  // mutation) demonstrated it permanently traps forward Tab progress at
  // the last stop once reached once).
  {
    const dom = await dumpDom(chrome, `${base}?testTabOutAndBackIn=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testTabOutAndBackIn=1 run did not mount cleanly\n${dom}`);
    }
    const escaped = dataAttr(dom, 'tab-out-and-back-in-escaped');
    if (escaped !== 'true') {
      throw new Error(`expected the forward Tab past the last stop to escape the cycle (not be consumed), got data-tab-out-and-back-in-escaped="${escaped}"\n${dom}`);
    }
    const reentryConsumed = dataAttr(dom, 'tab-out-and-back-in-reentry-consumed');
    if (reentryConsumed !== 'true') {
      throw new Error(`expected re-entry (blur then focus, a null-related_target arrival) to land on the first stop, so the next forward Tab is consumed, got data-tab-out-and-back-in-reentry-consumed="${reentryConsumed}"\n${dom}`);
    }
    console.log('PASS: tabbing out past the last stop and back in lands on the first stop again, not stuck at the last');
  }

  // 13. A `FocusEvent` with no `related_target` at all and no preceding
  // real Tab navigation -- the one remaining case this can happen in now
  // that the sentinel mechanism (checks 14-16 below) handles every real
  // Tab/Shift+Tab-in, same-origin frame boundary or not -- still defaults
  // to the *first* stop (`?testTabInAcrossFrameBoundary=1`, #423 review
  // round 4, trimmed round 6, see webgpu.html's own comment): the
  // immediately-following Shift+Tab must re-escape (not be consumed).
  // Rounds 4/5's own `pending_tab_shift`/`Window::top`/sibling-iframe
  // fallback mechanism, and this check's own former "Case 2" (a Shift+Tab
  // recorded on `window` resolving the same arrival backward instead), were
  // deleted entirely in round 6 -- see `crates/web/src/canvas.rs`'s module
  // doc for why a bounded fallback for the frame-boundary case
  // specifically is no longer needed once real Tab navigation always
  // passes through a sentinel first.
  {
    const dom = await dumpDom(chrome, `${base}?testTabInAcrossFrameBoundary=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testTabInAcrossFrameBoundary=1 run did not mount cleanly\n${dom}`);
    }
    const forwardEscaped = dataAttr(dom, 'tab-in-across-frame-forward-escaped');
    if (forwardEscaped !== 'true') {
      throw new Error(`expected a null-related_target focus with no recorded Tab keydown to still default to the first stop (so the following Shift+Tab re-escapes), got data-tab-in-across-frame-forward-escaped="${forwardEscaped}"\n${dom}`);
    }
    console.log('PASS: a null-related_target focus with no preceding Tab navigation still defaults to the first Tab stop');
  }

  // 14. Forward Tab-in via the *before* focus-trap sentinel lands on the
  // *first* stop (`?testTabInViaBeforeSentinel=1`, #423 review round 6,
  // see webgpu.html's own comment): the standard focus-trap sentinel
  // pattern (MUI's FocusTrap, react-focus-lock) that replaced rounds 4-5's
  // `window.top`/sibling-iframe keydown-listener approach entirely --
  // `mount` (`crates/web/src/canvas.rs`) inserts two invisible,
  // keyboard-focusable sentinels immediately before/after the canvas; the
  // browser's own native sequential focus navigation already crosses
  // frame boundaries correctly on its own (same-origin or not), so
  // whichever sentinel catches an incoming Tab/Shift+Tab always redirects
  // onto the canvas with a real, resolvable `related_target` (the
  // sentinel itself) -- no cross-frame introspection needed at all. Both
  // assertions run off the same arrival: a Shift+Tab immediately after
  // must re-escape (boundary, proving this landed on the *first* of this
  // fixture's real Tab stops, not some middle one), and a plain Tab right
  // after that must still be consumed (still mid-cycle) -- a dispatched
  // `keydown` that isn't consumed never actually moves real DOM focus for
  // a synthetic event, so the first assertion doesn't disturb the second.
  {
    const dom = await dumpDom(chrome, `${base}?testTabInViaBeforeSentinel=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testTabInViaBeforeSentinel=1 run did not mount cleanly\n${dom}`);
    }
    const shiftTabEscaped = dataAttr(dom, 'tab-in-via-before-sentinel-shift-tab-escaped');
    if (shiftTabEscaped !== 'true') {
      throw new Error(`expected focusing the before-sentinel to land on the first Tab stop (so the following Shift+Tab re-escapes), got data-tab-in-via-before-sentinel-shift-tab-escaped="${shiftTabEscaped}" -- wire_sentinel_listeners likely isn't redirecting the before-sentinel's focus onto the canvas\n${dom}`);
    }
    const tabConsumed = dataAttr(dom, 'tab-in-via-before-sentinel-tab-consumed');
    if (tabConsumed !== 'true') {
      throw new Error(`expected the following forward Tab (still mid-cycle) to be consumed, got data-tab-in-via-before-sentinel-tab-consumed="${tabConsumed}"\n${dom}`);
    }
    console.log('PASS: a Tab-in via the before-sentinel lands on the first Tab stop');
  }

  // 15. Backward Shift+Tab-in via the *after* focus-trap sentinel lands on
  // the *last* stop (`?testTabInViaAfterSentinel=1`, #423 review round 6,
  // see webgpu.html's own comment and check 14 above) -- the mirror image:
  // this is exactly what a real backward Shift+Tab-in arriving from
  // anywhere after the canvas in document order produces, same-document,
  // the top-level page, or a same-origin sibling iframe, with no
  // cross-frame introspection needed, unlike rounds 4-5's own approach.
  {
    const dom = await dumpDom(chrome, `${base}?testTabInViaAfterSentinel=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testTabInViaAfterSentinel=1 run did not mount cleanly\n${dom}`);
    }
    const tabEscaped = dataAttr(dom, 'tab-in-via-after-sentinel-tab-escaped');
    if (tabEscaped !== 'true') {
      throw new Error(`expected focusing the after-sentinel to land on the last Tab stop (so the following forward Tab re-escapes), got data-tab-in-via-after-sentinel-tab-escaped="${tabEscaped}" -- wire_sentinel_listeners likely isn't redirecting the after-sentinel's focus onto the canvas\n${dom}`);
    }
    const shiftTabConsumed = dataAttr(dom, 'tab-in-via-after-sentinel-shift-tab-consumed');
    if (shiftTabConsumed !== 'true') {
      throw new Error(`expected the following Shift+Tab (still mid-cycle) to be consumed, got data-tab-in-via-after-sentinel-shift-tab-consumed="${shiftTabConsumed}"\n${dom}`);
    }
    console.log('PASS: a Shift+Tab-in via the after-sentinel lands on the last Tab stop');
  }

  // 16. Both sentinels' own `tabIndex` toggles correctly with real canvas
  // focus/blur (`?testSentinelTabindexTogglesOnFocusBlur=1`, #423 review
  // round 6, see webgpu.html's own comment): `-1` (skipped by real Tab
  // navigation) while the canvas holds focus -- without this, escaping
  // the internal Tab cycle at a boundary would immediately re-enter via
  // the very sentinel it just passed, the same WCAG 2.1.2 keyboard trap
  // #423 was originally filed over -- and back to `0` (focusable again)
  // once the canvas loses focus, ready for the next entry.
  {
    const dom = await dumpDom(chrome, `${base}?testSentinelTabindexTogglesOnFocusBlur=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testSentinelTabindexTogglesOnFocusBlur=1 run did not mount cleanly\n${dom}`);
    }
    const onFocus = dataAttr(dom, 'sentinel-tabindex-on-focus');
    if (onFocus !== '-1,-1') {
      throw new Error(`expected both sentinels at tabindex -1 while the canvas holds focus, got data-sentinel-tabindex-on-focus="${onFocus}" -- wire_sentinel_listeners' canvas focus listener likely isn't toggling them\n${dom}`);
    }
    const onBlur = dataAttr(dom, 'sentinel-tabindex-on-blur');
    if (onBlur !== '0,0') {
      throw new Error(`expected both sentinels back at tabindex 0 once the canvas loses focus, got data-sentinel-tabindex-on-blur="${onBlur}" -- wire_sentinel_listeners' canvas blur listener likely isn't toggling them\n${dom}`);
    }
    console.log('PASS: both focus-trap sentinels toggle tabindex -1/0 with real canvas focus/blur');
  }

  // 17. A TextField click doesn't panic via the focus-listener's reentrant
  // path, and still flips both sentinels to tabindex -1
  // (`?testClickThenFocusIn=1`, #423 review round 2, extended round 6, see
  // webgpu.html's own comment): `CanvasApp::handle_text_field_focus_click`'s
  // own `canvas.focus()` call fires the canvas's `focus` DOM event
  // synchronously while `CanvasApp::on_pointer_up` (which called it) still
  // holds the app mutably borrowed. `wire_listeners`'s `focus` listener
  // uses `try_borrow_mut` to decline that reentrant call instead of
  // panicking -- but `wire_sentinel_listeners`'s own canvas `focus`
  // listener is deliberately independent of that borrow, so it must still
  // fire here: a real, trusted `.focus()` API call always fires a real
  // focus event regardless of what reentrant Rust-side state declined to
  // act on it, and a missed toggle here would reintroduce the keyboard
  // trap check 16 above locks in. `smokeState(dom) !== 'pass'` alone does
  // *not* catch the reentrancy regression: `dataset.smoke` is set once,
  // early, before any `?test…` block runs, and a panic inside a later DOM
  // listener never propagates back out to clear it (listener exceptions
  // report to `window`'s own `error` event and are otherwise swallowed) --
  // confirmed empirically by temporarily reverting `try_borrow_mut` to
  // `borrow_mut` during review: `smokeState` kept reading `'pass'` even
  // with the panic reintroduced. `windowErrors` (webgpu.html's own
  // collector) is what actually proves it.
  {
    const dom = await dumpDom(chrome, `${base}?testClickThenFocusIn=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testClickThenFocusIn=1 run did not mount cleanly\n${dom}`);
    }
    const errorCount = dataAttr(dom, 'click-then-focus-in-error-count');
    if (errorCount !== '0') {
      const firstError = dataAttr(dom, 'click-then-focus-in-first-error');
      throw new Error(`expected no uncaught window errors from clicking the Email field, got ${errorCount} (first: ${firstError}) -- the focus listener's reentrant canvas.focus() call likely panicked\n${dom}`);
    }
    const focusedNodeIsSome = dataAttr(dom, 'click-then-focus-in-node-is-some');
    if (focusedNodeIsSome !== 'true') {
      throw new Error(`expected a click on the Email field to still set a real focused_node despite the reentrant focus event, got data-click-then-focus-in-node-is-some="${focusedNodeIsSome}"\n${dom}`);
    }
    const sentinelTabindex = dataAttr(dom, 'click-then-focus-in-sentinel-tabindex');
    if (sentinelTabindex !== '-1,-1') {
      throw new Error(`expected both sentinels at tabindex -1 after the reentrant click-driven focus, got data-click-then-focus-in-sentinel-tabindex="${sentinelTabindex}" -- the tabindex toggle listener likely isn't independent of the reentrant-borrow decline\n${dom}`);
    }
    console.log('PASS: clicking a TextField does not panic via the focus listener\'s reentrant canvas.focus() call, and still toggles both sentinels to tabindex -1');
  }

  // 18. Theme sync, both triggers, both sides (#484 review, round 3): the
  // status-text color fix made `#result` inherit its color from `body`'s
  // regular CSS-variable-driven `color` instead of a hardcoded override —
  // but that color only ever tracks the real theme if the DOM actually
  // carries the `.dark` class tokens.css's variables key off. `canvas_start`
  // (Rust) reads `?theme=` for its own GPU-canvas palette and reacts to
  // index.html's runtime theme-toggle postMessage on its own, but neither
  // ever touched the DOM — so `#result`'s text silently stayed pinned to
  // the light-theme foreground color regardless of the canvas's actual
  // theme, unreadable against a dark canvas. Round 3 review: a prior version
  // of this check dispatched `?testThemeToggle=` *before* `canvas_start()`
  // even started, when `canvas_start`'s own 'message' listener doesn't
  // exist yet — able to pass even with the DOM and canvas left on opposite
  // themes, since it only ever asserted the DOM side. Dispatched after
  // mount instead (webgpu.html's own change, same round), this now asserts
  // *both* the DOM `.dark` class and the canvas's own
  // `debug_background_color()` agree, so a regression leaving either side
  // stale is actually caught.
  {
    const darkLoadDom = await dumpDom(chrome, `${base}?theme=dark`);
    if (smokeState(darkLoadDom) !== 'pass') {
      throw new Error(`?theme=dark run did not mount cleanly\n${darkLoadDom}`);
    }
    if (!/<body[^>]*\bclass="[^"]*\bdark\b[^"]*"/.test(darkLoadDom)) {
      throw new Error(`expected <body> to carry the "dark" class on initial ?theme=dark load (tokens.css's --foreground/--background key off it, and so does #result's color) -- got no dark class in the dumped DOM\n${darkLoadDom}`);
    }
    if (canvasBackgroundIsDark(darkLoadDom) !== true) {
      throw new Error(`expected the canvas's own background to be the dark theme's on initial ?theme=dark load, got data-canvas-background-color="${dataAttr(darkLoadDom, 'canvas-background-color')}"\n${darkLoadDom}`);
    }
    console.log('PASS: initial ?theme=dark load applies the DOM .dark class and the canvas\'s own dark palette');

    const lightLoadDom = await dumpDom(chrome, base);
    if (/<body[^>]*\bclass="[^"]*\bdark\b[^"]*"/.test(lightLoadDom)) {
      throw new Error(`expected no "dark" class on <body> with no ?theme= param (default light), got one in the dumped DOM\n${lightLoadDom}`);
    }
    if (canvasBackgroundIsDark(lightLoadDom) !== false) {
      throw new Error(`expected the canvas's own background to be the light theme's with no ?theme= param, got data-canvas-background-color="${dataAttr(lightLoadDom, 'canvas-background-color')}"\n${lightLoadDom}`);
    }
    console.log('PASS: default (no ?theme=) load leaves the DOM .dark class off and the canvas on its light palette');

    // `?testThemeToggle=dark` (no `?theme=` of its own, so the canvas mounts
    // light first): webgpu.html dispatches this postMessage *after*
    // `canvas_start()` resolves, so it reaches both listeners — proves the
    // steady-state toggle path (a user flipping the theme once the canvas
    // is already live, the common case) updates the DOM and the canvas
    // together.
    const toggleToDarkDom = await dumpDom(chrome, `${base}?testThemeToggle=dark`);
    if (smokeState(toggleToDarkDom) !== 'pass') {
      throw new Error(`?testThemeToggle=dark run did not mount cleanly\n${toggleToDarkDom}`);
    }
    if (!/<body[^>]*\bclass="[^"]*\bdark\b[^"]*"/.test(toggleToDarkDom)) {
      throw new Error(`expected a runtime theme-toggle postMessage (the same message index.html's toggle sends) to apply the DOM .dark class, got none in the dumped DOM\n${toggleToDarkDom}`);
    }
    if (canvasBackgroundIsDark(toggleToDarkDom) !== true) {
      throw new Error(`expected a runtime theme-toggle postMessage to dark to also flip the canvas's own background to the dark theme's (not just the DOM .dark class), got data-canvas-background-color="${dataAttr(toggleToDarkDom, 'canvas-background-color')}"\n${toggleToDarkDom}`);
    }
    console.log('PASS: a runtime theme-toggle postMessage to dark applies the DOM .dark class AND the canvas\'s own palette');

    const toggleToLightDom = await dumpDom(chrome, `${base}?theme=dark&testThemeToggle=light`);
    if (smokeState(toggleToLightDom) !== 'pass') {
      throw new Error(`?theme=dark&testThemeToggle=light run did not mount cleanly\n${toggleToLightDom}`);
    }
    if (/<body[^>]*\bclass="[^"]*\bdark\b[^"]*"/.test(toggleToLightDom)) {
      throw new Error(`expected a runtime theme-toggle postMessage back to light to remove the DOM .dark class set by the initial ?theme=dark load, got it still present in the dumped DOM\n${toggleToLightDom}`);
    }
    if (canvasBackgroundIsDark(toggleToLightDom) !== false) {
      throw new Error(`expected a runtime theme-toggle postMessage back to light to also flip the canvas's own background back to the light theme's (not just the DOM .dark class), got data-canvas-background-color="${dataAttr(toggleToLightDom, 'canvas-background-color')}"\n${toggleToLightDom}`);
    }
    console.log('PASS: a runtime theme-toggle postMessage back to light removes the DOM .dark class AND reverts the canvas\'s own palette');
  }

  // 19. Theme toggle fully delivered *during* the load window, before
  // `canvas_start()` even starts (`?testThemeDuringLoad=dark`, #484 review
  // round 2's original gap): webgpu.html dispatches this one before
  // `await import(...)`/`await init()`/`canvas_start()`'s own
  // `mount(...).await` — real async I/O that genuinely yields the event
  // loop, long enough for the message to be fully delivered to this page's
  // own listener (DOM) well before mount resolves, with nothing left
  // in-flight by the time `canvas_start`'s own listener registers. Proves
  // the reconciliation step's basic job: pick up a toggle the canvas's own
  // listener missed entirely because it didn't exist yet.
  {
    const dom = await dumpDom(chrome, `${base}?testThemeDuringLoad=dark`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testThemeDuringLoad=dark run did not mount cleanly\n${dom}`);
    }
    if (!/<body[^>]*\bclass="[^"]*\bdark\b[^"]*"/.test(dom)) {
      throw new Error(`expected a theme toggle delivered during the load window to apply the DOM .dark class, got none in the dumped DOM\n${dom}`);
    }
    if (canvasBackgroundIsDark(dom) !== true) {
      throw new Error(`expected the post-mount reconciliation to pick up a theme toggle that landed during the load window and apply it to the canvas too (not just the DOM), got data-canvas-background-color="${dataAttr(dom, 'canvas-background-color')}"\n${dom}`);
    }
    console.log('PASS: a theme toggle delivered during the load window (before canvas_start even starts) reaches the DOM and, via reconciliation, the canvas');
  }

  // 20. Theme toggle still *in flight* (queued, undelivered) at the exact
  // moment `canvas_start()` resolves (`?testThemeInFlightAtMount=dark`,
  // #484 review round 4): webgpu.html dispatches this synchronously, in the
  // same microtask continuation `await canvas_start()` resumes into,
  // *before* the reconciliation call — so `lastRequestedTheme` is
  // deliberately stale when reconciliation reads it, and the message is
  // still undelivered (postMessage delivery is always a separate queued
  // task). A round-3-shaped fix that replays via another `postMessage` here
  // would race this real message and could land *after* it, silently
  // reverting it back to whatever stale value reconciliation read — this
  // checks the FINAL state (after everything has actually been delivered)
  // matches the real, newer toggle, not the stale one reconciliation saw.
  {
    const dom = await dumpDom(chrome, `${base}?testThemeInFlightAtMount=dark`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testThemeInFlightAtMount=dark run did not mount cleanly\n${dom}`);
    }
    if (!/<body[^>]*\bclass="[^"]*\bdark\b[^"]*"/.test(dom)) {
      throw new Error(`expected a theme toggle still in flight at mount completion to still end up applying the DOM .dark class, got none in the dumped DOM\n${dom}`);
    }
    if (canvasBackgroundIsDark(dom) !== true) {
      throw new Error(`expected a theme toggle still in flight at the exact moment canvas_start() resolves to end up applied to the canvas too, not silently reverted by a stale reconciliation value (#484 review round 4), got data-canvas-background-color="${dataAttr(dom, 'canvas-background-color')}"\n${dom}`);
    }
    console.log('PASS: a theme toggle still in flight at the exact moment canvas_start() resolves is not clobbered by the post-mount reconciliation');
  }

  // 21. Arrow/Page Up/Down/Home/End actually page a Tab-focused
  // `ScrollArea` (`?testScrollAreaKeyboardScroll=1`, #495 review): once
  // #495 made the fixture's `ScrollArea` itself a Tab stop, these keys
  // must do something once Tab lands on it, or it's a `<div
  // tabindex="0">` that paints a focus ring and does nothing -- the key
  // event would otherwise fall through unconsumed to the browser's own
  // native page scroll (see webgpu.html's own comment for why that's
  // actively wrong on this page). `debug_scroll_offset_sum()` stands in
  // for the pixel-unreliable WebGPU canvas, same as check 6's own
  // `?testWheel=…` already relies on it for the identical reason.
  {
    const dom = await dumpDom(chrome, `${base}?testScrollAreaKeyboardScroll=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testScrollAreaKeyboardScroll=1 run did not mount cleanly\n${dom}`);
    }
    const allConsumed = dataAttr(dom, 'scroll-area-keyboard-all-consumed');
    if (allConsumed !== 'true') {
      throw new Error(`expected every one of ArrowDown/PageDown/ArrowUp/PageUp/End/Home to be consumed (preventDefault called) while focused on the ScrollArea, got data-scroll-area-keyboard-all-consumed="${allConsumed}" -- apply_key_to_scroll_area likely isn't wired into on_key_down, so the browser's own native page scroll would fire instead\n${dom}`);
    }
    const arrowDownIncreased = dataAttr(dom, 'scroll-area-arrow-down-increased');
    if (arrowDownIncreased !== 'true') {
      throw new Error(`expected ArrowDown to increase the ScrollArea's offset, got data-scroll-area-arrow-down-increased="${arrowDownIncreased}"\n${dom}`);
    }
    const pageDownIncreased = dataAttr(dom, 'scroll-area-page-down-increased');
    if (pageDownIncreased !== 'true') {
      throw new Error(`expected PageDown to increase the ScrollArea's offset further, got data-scroll-area-page-down-increased="${pageDownIncreased}"\n${dom}`);
    }
    const arrowUpDecreased = dataAttr(dom, 'scroll-area-arrow-up-decreased');
    if (arrowUpDecreased !== 'true') {
      throw new Error(`expected ArrowUp to decrease the ScrollArea's offset, got data-scroll-area-arrow-up-decreased="${arrowUpDecreased}"\n${dom}`);
    }
    const pageUpDecreased = dataAttr(dom, 'scroll-area-page-up-decreased');
    if (pageUpDecreased !== 'true') {
      throw new Error(`expected PageUp to decrease the ScrollArea's offset further than ArrowUp alone, got data-scroll-area-page-up-decreased="${pageUpDecreased}"\n${dom}`);
    }
    const endReachedMax = dataAttr(dom, 'scroll-area-end-reached-max');
    if (endReachedMax !== 'true') {
      throw new Error(`expected End to jump the ScrollArea's offset to its max, got data-scroll-area-end-reached-max="${endReachedMax}"\n${dom}`);
    }
    const homeReachedZero = dataAttr(dom, 'scroll-area-home-reached-zero');
    if (homeReachedZero !== 'true') {
      throw new Error(`expected Home to jump the ScrollArea's offset back to zero, got data-scroll-area-home-reached-zero="${homeReachedZero}"\n${dom}`);
    }
    console.log('PASS: Arrow/Page Up/Down/Home/End actually page a Tab-focused ScrollArea, consuming the event instead of falling through to page scroll');
  }

  // 22. `#result`'s vertical position regression (#518): at a viewport
  // taller than the combined fixture (900x3400), `#result` must land
  // at the mounted content's own bottom edge
  // (`data-content-height`, CanvasApp::rebuild_and_render's write, CSS
  // px — see that method's own doc comment), not the viewport's/
  // `canvas.height`'s. `canvas.height` stays pinned to the *viewport*
  // whenever content is shorter than it (`growth_target`'s own doc) — the
  // exact bug #518 reports: positioning `#result` from that instead would
  // leave it at the viewport's bottom. A viewport taller than the content (unlike check 5's
  // short-window growth check, which wants the opposite) is what actually
  // exercises this: at a viewport shorter than the content, `canvas.height`
  // and the real content height coincide, masking the bug entirely.
  //
  // #518 review round 2: `resultTop` is `contentHeight` minus
  // `canvas_root()`'s own trailing `p-6` bottom padding (24px, #483, see
  // webgpu.html's own comment on this), not `contentHeight` itself — that
  // wrapper's own bottom edge sits 24px past the ScrollArea's own bottom
  // edge, the actual last content in the tree. Check 24 below covers the
  // *that* 24px specifically against an independent reference
  // measurement; this check only needs to tolerate it here instead of
  // asserting an exact match against the unadjusted `contentHeight`.
  {
    const dom = await dumpDom(chrome, base, { windowSize: '900,3400' });
    if (smokeState(dom) !== 'pass') {
      throw new Error(`900x3400 run did not mount cleanly\n${dom}`);
    }
    const contentHeight = Number(dataAttr(dom, 'content-height'));
    if (!Number.isFinite(contentHeight) || contentHeight <= 0) {
      throw new Error(`expected CanvasApp::rebuild_and_render to have written a positive data-content-height onto #mikui-canvas (#518), got data-content-height="${dataAttr(dom, 'content-height')}"\n${dom}`);
    }
    const resultTop = resultTopPx(dom);
    if (resultTop === null) {
      throw new Error(`expected webgpu.html's own script to have written an inline style="top: …px" onto #result from data-content-height (#518), got none\n${dom}`);
    }
    const canvasRootBottomPaddingPx = 24; // canvas_root()'s own `p-6`, #483
    if (Math.abs(resultTop - (contentHeight - canvasRootBottomPaddingPx)) > 1) {
      throw new Error(`expected #result's top (${resultTop}px) to track the mounted content's own data-content-height (${contentHeight}px) minus canvas_root()'s ${canvasRootBottomPaddingPx}px bottom padding within a px, got a ${Math.abs(resultTop - (contentHeight - canvasRootBottomPaddingPx))}px gap\n${dom}`);
    }
    const size = canvasSize(dom);
    if (!size || contentHeight >= size.height - 1) {
      throw new Error(`expected content (${contentHeight}px) to be shorter than the viewport-sized backing store (${size?.height}px) to exercise #518\n${dom}`);
    }
    console.log(`PASS: #result's top (${resultTop}px) tracks the mounted content height (${contentHeight}px) minus bottom padding in a 900x3400 window`);
  }

  // 23. `#result` must stay reachable by scroll once its `top` became a
  // content-relative coordinate (check 22, #518 review): at a viewport
  // *shorter* than the content (1280x500 -- the same short window check 5
  // already uses to exercise the canvas's own grow-to-content write,
  // #374 review round 5), `#result`'s `top` lands below the fold. A
  // `position: fixed` `#result` would stay stuck there regardless of
  // scrolling (fixed elements never move with page scroll) -- the exact
  // regression a prior round of this fix introduced by making `top` a
  // content coordinate while leaving `position: fixed` in place.
  // `?testResultScrollReachable=1` (webgpu.html) scrolls the document to
  // its own bottom and reports whether `#result`'s post-scroll
  // `getBoundingClientRect()` actually intersects the viewport.
  {
    const dom = await dumpDom(chrome, `${base}?testResultScrollReachable=1`, { windowSize: '1280,500' });
    if (smokeState(dom) !== 'pass') {
      throw new Error(`short-window scroll-reachability run did not mount cleanly\n${dom}`);
    }
    const styleHeight = canvasStyleHeightPx(dom);
    if (styleHeight === null || styleHeight <= 500) {
      throw new Error(`expected the canvas to have grown past the 500px viewport (#374 review round 5) so this check actually exercises scrolling past the fold, got canvas style height ${styleHeight}\n${dom}`);
    }
    const resultTop = resultTopPx(dom);
    if (resultTop === null || resultTop <= 500) {
      throw new Error(`expected #result's top (${resultTop}) to land below the 500px viewport -- otherwise this check isn't exercising the below-the-fold case at all\n${dom}`);
    }
    const visibleAfterScroll = dataAttr(dom, 'result-visible-after-scroll');
    if (visibleAfterScroll !== 'true') {
      throw new Error(`expected #result (top: ${resultTop}px) to be reachable by scrolling the document to its own bottom -- got data-result-visible-after-scroll="${visibleAfterScroll}" (a 'position: fixed' #result would never move with page scroll and would fail this permanently)\n${dom}`);
    }
    console.log(`PASS: #result (top: ${resultTop}px, below the 500px viewport) scrolls into view when the document scrolls to its own bottom, instead of staying fixed in place`);
  }

  // 24. `#result` must land right at the *last row's* own bottom edge, not
  // `canvas_root()`'s wrapper's (#518 review round 2): `data-content-
  // height` is that wrapper's own bottom edge, which includes its `p-6`
  // bottom padding (24px, #483) past the last row -- positioning `#result`
  // straight from it (no correction) leaves it 24px too low. Checking
  // that against `data-content-height` itself (as check 22 does) can't
  // catch this: it's the same padded value on both sides of the
  // comparison, so a consistently-wrong offset still "matches". Instead,
  // compare a genuinely independent measurement from each page:
  // shadcn.html's own self-check (`data-result-gap-from-last-row`) reads
  // the REAL gap between `#result`'s own previous sibling's bottom border
  // and `#result`'s top edge via `getBoundingClientRect()` -- the two
  // panes' cards aren't offset-aligned to begin with (a pre-existing ~5px
  // baseline difference unrelated to this issue), so this compares that
  // RELATIVE gap against the canvas pane's own (`resultTop` minus the
  // wrapper's bottom edge with its `p-6` padding subtracted back out), not
  // an absolute y-coordinate.
  //
  // "Last row" rather than "the ScrollArea" (#580/#598 review round 3):
  // this check predates Badge/Toggle/Slider/SegmentedSelect rendering
  // after the ScrollArea in both `canvas_root()` and `shadcn.html` — back
  // when the ScrollArea genuinely was the last row, "gap from the
  // ScrollArea" and "gap from the last row" were the same measurement.
  // They aren't any more, so both sides of this comparison were updated to
  // the more general one, which (unlike a ScrollArea-specific measurement)
  // also needs no change the next time a row is appended after this one.
  {
    const dom = await dumpDom(chrome, base, { windowSize: '900,1000' });
    if (smokeState(dom) !== 'pass') {
      throw new Error(`900x1000 run did not mount cleanly\n${dom}`);
    }
    const contentHeight = Number(dataAttr(dom, 'content-height'));
    const resultTop = resultTopPx(dom);
    if (!Number.isFinite(contentHeight) || resultTop === null) {
      throw new Error(`expected both data-content-height and #result's inline top to be present\n${dom}`);
    }
    const canvasRootBottomPaddingPx = 24; // canvas_root()'s own `p-6`, #483
    const canvasGap = resultTop - (contentHeight - canvasRootBottomPaddingPx);

    const shadcnDom = await dumpDom(chrome, `http://127.0.0.1:${port}/shadcn.html`);
    if (smokeState(shadcnDom) !== 'pass') {
      throw new Error(`shadcn.html reference run did not mount cleanly\n${shadcnDom}`);
    }
    const domGap = Number(dataAttr(shadcnDom, 'result-gap-from-last-row'));
    if (!Number.isFinite(domGap)) {
      throw new Error(`expected shadcn.html's own self-check to have written a numeric data-result-gap-from-last-row\n${shadcnDom}`);
    }

    if (Math.abs(canvasGap - domGap) > 1) {
      throw new Error(`expected the canvas pane's #result-to-last-row gap (${canvasGap}px) to match shadcn.html's own reference gap (${domGap}px) within a px, got a ${Math.abs(canvasGap - domGap)}px difference -- #result is landing at the wrong distance from the last row's own bottom edge\n${dom}`);
    }
    console.log(`PASS: #result sits ${canvasGap}px from the last row's own bottom edge in the canvas pane, matching shadcn.html's reference gap (${domGap}px)`);
  }

  // 25. `CanvasApp::confirm_dialog` is a real, DOM-event-driven
  // `InputRouter` caller (`?testConfirmDialog=1`, #385 PR review): opens
  // a confirm dialog via `debug_open_confirm_dialog`, then drives its
  // modal-stack/Tab-trap/Escape contract with real `canvas.dispatchEvent`
  // `KeyboardEvent`s the same way check 7/10 above drive the main tree's
  // own Tab-focus traversal -- proof this wiring isn't dead code, not
  // just that it compiles. See `webgpu.html`'s own comment for why
  // backdrop-click/pointer-click-on-OK aren't re-driven here (covered
  // instead by `mikui-wgpu`'s native `confirm_dialog` test suite).
  {
    const dom = await dumpDom(chrome, `${base}?testConfirmDialog=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testConfirmDialog=1 run did not mount cleanly\n${dom}`);
    }
    const openedIsOpen = dataAttr(dom, 'confirm-dialog-opened-is-open');
    if (openedIsOpen !== 'true') {
      throw new Error(`expected debug_open_confirm_dialog to open a real dialog, got data-confirm-dialog-opened-is-open="${openedIsOpen}"\n${dom}`);
    }
    const firstTab = dataAttr(dom, 'confirm-dialog-first-tab-focus');
    if (firstTab !== 'ok') {
      throw new Error(`expected the first Tab inside an open dialog to land on OK, got data-confirm-dialog-first-tab-focus="${firstTab}"\n${dom}`);
    }
    const secondTab = dataAttr(dom, 'confirm-dialog-second-tab-focus');
    if (secondTab !== 'cancel') {
      throw new Error(`expected the second Tab to land on Cancel, got data-confirm-dialog-second-tab-focus="${secondTab}"\n${dom}`);
    }
    const shiftTab = dataAttr(dom, 'confirm-dialog-shift-tab-focus');
    if (shiftTab !== 'ok') {
      throw new Error(`expected Shift+Tab to cycle back to OK, got data-confirm-dialog-shift-tab-focus="${shiftTab}"\n${dom}`);
    }
    const enterClosedIsOpen = dataAttr(dom, 'confirm-dialog-enter-closed-is-open');
    if (enterClosedIsOpen !== 'false') {
      throw new Error(`expected Enter on the Tab-trapped OK control to close the dialog, got data-confirm-dialog-enter-closed-is-open="${enterClosedIsOpen}"\n${dom}`);
    }
    const enterResult = dataAttr(dom, 'confirm-dialog-enter-result');
    if (enterResult !== 'ok') {
      throw new Error(`expected Enter on OK to fire an "ok" result, got data-confirm-dialog-enter-result="${enterResult}"\n${dom}`);
    }
    const escapeClosedIsOpen = dataAttr(dom, 'confirm-dialog-escape-closed-is-open');
    if (escapeClosedIsOpen !== 'false') {
      throw new Error(`expected Escape to close a reopened dialog, got data-confirm-dialog-escape-closed-is-open="${escapeClosedIsOpen}"\n${dom}`);
    }
    const escapeResult = dataAttr(dom, 'confirm-dialog-escape-result');
    if (escapeResult !== 'cancel') {
      throw new Error(`expected Escape to fire a "cancel" result, got data-confirm-dialog-escape-result="${escapeResult}"\n${dom}`);
    }
    console.log('PASS: CanvasApp::confirm_dialog opens for real and its Tab-trap/Enter/Escape all fire through real DOM keydown events, end to end');

    // Review round 2 (#385 PR review): a held key's trailing OS repeat,
    // or its eventual key-up, must stay swallowed even after the very
    // press that closed the dialog -- `dispatchEvent` returns `false`
    // exactly when `preventDefault()` ran.
    const escapeRepeat = dataAttr(dom, 'confirm-dialog-escape-repeat-after-close-dispatch-return');
    if (escapeRepeat !== 'false') {
      throw new Error(`expected a held Escape's repeat after the dialog it closed to still be prevented, got data-confirm-dialog-escape-repeat-after-close-dispatch-return="${escapeRepeat}"\n${dom}`);
    }
    const spaceActivation = dataAttr(dom, 'confirm-dialog-space-activation-dispatch-return');
    if (spaceActivation !== 'false') {
      throw new Error(`expected Space to activate the Tab-trapped control (and be prevented), got data-confirm-dialog-space-activation-dispatch-return="${spaceActivation}"\n${dom}`);
    }
    const spaceRepeat = dataAttr(dom, 'confirm-dialog-space-repeat-after-activation-dispatch-return');
    if (spaceRepeat !== 'false') {
      throw new Error(`expected a held Space's repeat after it activated OK to still be prevented, got data-confirm-dialog-space-repeat-after-activation-dispatch-return="${spaceRepeat}"\n${dom}`);
    }
    const spaceKeyup = dataAttr(dom, 'confirm-dialog-space-keyup-after-activation-dispatch-return');
    if (spaceKeyup !== 'false') {
      throw new Error(`expected the key-up of the Space that activated OK to still be prevented, got data-confirm-dialog-space-keyup-after-activation-dispatch-return="${spaceKeyup}"\n${dom}`);
    }
    console.log('PASS: a held key\'s trailing repeat/key-up after CanvasApp::confirm_dialog already closed stays swallowed, not leaked to whatever it had been covering');

    // Review round 3 (#385 PR review): a backdrop press dismisses the
    // dialog from inside `on_pointer_down` itself, before any pointer
    // capture is set -- if the matching release lands outside the
    // canvas (simulated by never dispatching one at all), gesture
    // ownership must not stay stuck once a move reports no buttons held.
    const backdropDismissedIsOpen = dataAttr(dom, 'confirm-dialog-backdrop-dismissed-is-open');
    if (backdropDismissedIsOpen !== 'false') {
      throw new Error(`expected a backdrop press to close the dialog, got data-confirm-dialog-backdrop-dismissed-is-open="${backdropDismissedIsOpen}"\n${dom}`);
    }
    const stuckBeforeMove = dataAttr(dom, 'confirm-dialog-gesture-stuck-before-move');
    if (stuckBeforeMove !== 'true') {
      throw new Error(`expected the gesture to still be latched right after a backdrop dismiss with no matching release, got data-confirm-dialog-gesture-stuck-before-move="${stuckBeforeMove}"\n${dom}`);
    }
    const stuckAfterMove = dataAttr(dom, 'confirm-dialog-gesture-stuck-after-move');
    if (stuckAfterMove !== 'false') {
      throw new Error(`expected a pointermove reporting no buttons held to clear the stuck gesture, got data-confirm-dialog-gesture-stuck-after-move="${stuckAfterMove}"\n${dom}`);
    }
    console.log('PASS: a backdrop dismiss whose release never reaches the canvas does not leave gesture ownership stuck forever');

    // Review round 5 (#385 PR review): a key held before the dialog
    // opens must still have its browser default prevented once the
    // modal is open, even though the repeat replays a stale, pre-dialog
    // `Ignored` verdict that `ConfirmDialogController` has no override
    // for on a repeat (only on a fresh press or a release).
    const tabRepeatAfterOpen = dataAttr(dom, 'confirm-dialog-tab-repeat-after-open-dispatch-return');
    if (tabRepeatAfterOpen !== 'false') {
      throw new Error(`expected a Tab repeat delivered after the dialog opened to be prevented even though it was first pressed before the dialog opened, got data-confirm-dialog-tab-repeat-after-open-dispatch-return="${tabRepeatAfterOpen}"\n${dom}`);
    }
    console.log('PASS: a key already held before the dialog opens still gets its browser default prevented on repeat once the modal is open');

    // Review round 5 (#385 PR review): wheel input had no dialog gate of
    // its own -- a covered ScrollArea must not move, and the event must
    // not fall through to native page scroll either, while a dialog is
    // open.
    const wheelPrevented = dataAttr(dom, 'confirm-dialog-wheel-prevented');
    if (wheelPrevented !== 'true') {
      throw new Error(`expected a wheel event over the covered ScrollArea to be prevented while the dialog is open, got data-confirm-dialog-wheel-prevented="${wheelPrevented}"\n${dom}`);
    }
    const wheelOffsetUnchanged = dataAttr(dom, 'confirm-dialog-wheel-offset-unchanged');
    if (wheelOffsetUnchanged !== 'true') {
      throw new Error(`expected the covered ScrollArea's own offset to stay put while the dialog is open, got data-confirm-dialog-wheel-offset-unchanged="${wheelOffsetUnchanged}"\n${dom}`);
    }
    console.log('PASS: wheel input over a dialog-covered ScrollArea stays fully inert while the dialog is open');

    // Review round 6 (#385 PR review): a second, unrelated touch
    // releasing over OK must not confirm the dialog before the pointer
    // that actually pressed OK has released.
    const foreignReleaseIsOpen = dataAttr(dom, 'confirm-dialog-foreign-release-is-open');
    if (foreignReleaseIsOpen !== 'true') {
      throw new Error(`expected an unrelated pointer's release over OK to leave the dialog open, got data-confirm-dialog-foreign-release-is-open="${foreignReleaseIsOpen}"\n${dom}`);
    }
    const foreignReleaseResult = dataAttr(dom, 'confirm-dialog-foreign-release-result');
    if (foreignReleaseResult !== '') {
      throw new Error(`expected an unrelated pointer's release over OK to fire no result, got data-confirm-dialog-foreign-release-result="${foreignReleaseResult}"\n${dom}`);
    }
    const owningReleaseResult = dataAttr(dom, 'confirm-dialog-owning-release-result');
    if (owningReleaseResult !== 'ok') {
      throw new Error(`expected the pointer that actually pressed OK to fire the "ok" result on its own release, got data-confirm-dialog-owning-release-result="${owningReleaseResult}"\n${dom}`);
    }
    console.log('PASS: an unrelated pointer releasing over OK does not confirm the dialog before the pressing pointer releases');

    // Review round 7 (#385 PR review): a `pointerleave` from a pointer
    // other than the one that owns the dialog's in-flight gesture must
    // not clear it either -- per the Pointer Events spec, browsers fire
    // `pointerleave` after a non-hovering pointer's own release too.
    const foreignLeaveIsOpen = dataAttr(dom, 'confirm-dialog-foreign-leave-is-open');
    if (foreignLeaveIsOpen !== 'true') {
      throw new Error(`expected an unrelated pointer's own pointerleave to leave the dialog open and still armed, got data-confirm-dialog-foreign-leave-is-open="${foreignLeaveIsOpen}"\n${dom}`);
    }
    const foreignLeaveResult = dataAttr(dom, 'confirm-dialog-foreign-leave-result');
    if (foreignLeaveResult !== '') {
      throw new Error(`expected an unrelated pointer's own pointerleave to fire no result, got data-confirm-dialog-foreign-leave-result="${foreignLeaveResult}"\n${dom}`);
    }
    const afterForeignLeaveResult = dataAttr(dom, 'confirm-dialog-after-foreign-leave-result');
    if (afterForeignLeaveResult !== 'ok') {
      throw new Error(`expected the pointer that actually pressed OK to still fire the "ok" result on its own release after an unrelated pointerleave, got data-confirm-dialog-after-foreign-leave-result="${afterForeignLeaveResult}"\n${dom}`);
    }
    console.log('PASS: an unrelated pointer\'s own pointerleave does not clear the dialog\'s armed state');

    // Review round 7 (#385 PR review): a cancelled touch must not leave
    // the dialog permanently "owned" by a pointer that will never
    // release -- a later touch's own press/release must still work.
    const afterCancelResult = dataAttr(dom, 'confirm-dialog-after-cancel-result');
    if (afterCancelResult !== 'ok') {
      throw new Error(`expected a fresh pointer's press/release on OK to still fire "ok" after the first pointer's own press was cancelled, got data-confirm-dialog-after-cancel-result="${afterCancelResult}"\n${dom}`);
    }
    console.log('PASS: a cancelled pointer does not permanently block the dialog for later pointers');

    // Review round 8 (#385 PR review): press OK with the mouse, drag
    // outside the canvas, and release outside -- the dialog must
    // recover that abandoned gesture (without closing or confirming
    // itself) as soon as the mouse returns with no buttons held, even
    // though it's still open the whole time (unlike a backdrop press,
    // which closes immediately).
    const abandonedMouseIsOpen = dataAttr(dom, 'confirm-dialog-abandoned-mouse-is-open');
    if (abandonedMouseIsOpen !== 'true') {
      throw new Error(`expected the dialog to stay open after recovering an abandoned mouse gesture, got data-confirm-dialog-abandoned-mouse-is-open="${abandonedMouseIsOpen}"\n${dom}`);
    }
    const abandonedMouseResult = dataAttr(dom, 'confirm-dialog-abandoned-mouse-result');
    if (abandonedMouseResult !== '') {
      throw new Error(`expected recovering an abandoned mouse gesture to fire no result, got data-confirm-dialog-abandoned-mouse-result="${abandonedMouseResult}"\n${dom}`);
    }
    const afterAbandonedMouseResult = dataAttr(dom, 'confirm-dialog-after-abandoned-mouse-result');
    if (afterAbandonedMouseResult !== 'ok') {
      throw new Error(`expected a fresh pointer's press/release on OK to still fire "ok" after an abandoned mouse gesture was recovered, got data-confirm-dialog-after-abandoned-mouse-result="${afterAbandonedMouseResult}"\n${dom}`);
    }
    console.log('PASS: an abandoned mouse gesture (pressed, dragged outside, released outside) does not permanently block the dialog for later pointers');

    // Review round 9 (#385 PR review): real pointer capture is the
    // root fix for rounds 3/7/8's own separate trigger-specific
    // patches. These checks are regression coverage of
    // on_pointer_up/on_pointer_cancel's own ownership-clearing logic
    // for the three sequences the review named -- not a verification
    // of DOM-level capture retargeting itself, which a synthetic
    // dispatchEvent cannot exercise (setPointerCapture on such a
    // pointer id throws "No active pointer with the given id is
    // found" in this environment, confirmed directly).
    const mouseDragReleaseOutsideResult = dataAttr(dom, 'confirm-dialog-mouse-drag-release-outside-result');
    if (mouseDragReleaseOutsideResult !== '') {
      throw new Error(`expected a release far outside the canvas, away from the armed button, to fire no result (same as a native <button>), got data-confirm-dialog-mouse-drag-release-outside-result="${mouseDragReleaseOutsideResult}"\n${dom}`);
    }
    const afterMouseDragReleaseOutsideResult = dataAttr(dom, 'confirm-dialog-after-mouse-drag-release-outside-result');
    if (afterMouseDragReleaseOutsideResult !== 'ok') {
      throw new Error(`expected a fresh pointer's press/release on OK to still fire "ok" after a mouse drag-release-outside with no intervening move or blur, got data-confirm-dialog-after-mouse-drag-release-outside-result="${afterMouseDragReleaseOutsideResult}"\n${dom}`);
    }
    const touchCancelResult = dataAttr(dom, 'confirm-dialog-touch-cancel-result');
    if (touchCancelResult !== 'ok') {
      throw new Error(`expected a fresh pointer's press/release on OK to still fire "ok" after a touch press on OK was cancelled, got data-confirm-dialog-touch-cancel-result="${touchCancelResult}"\n${dom}`);
    }
    const penCancelResult = dataAttr(dom, 'confirm-dialog-pen-cancel-result');
    if (penCancelResult !== 'ok') {
      throw new Error(`expected a fresh pointer's press/release on OK to still fire "ok" after a pen press on OK was cancelled, got data-confirm-dialog-pen-cancel-result="${penCancelResult}"\n${dom}`);
    }
    console.log('PASS: mouse drag-release-outside, touch-cancel, and pen-cancel sequences all recover the dialog for later pointers');

    // Review round 10 (#385 PR review): two more edge cases in the
    // same area.
    //
    // (1) The round-3 recovery branch must only clear ownership for
    // the pointer that actually owns it -- an unrelated pointer's own
    // idle hover must not clear a different pointer's own still-pending
    // backdrop-dismiss gesture early.
    const foreignMoveGestureStillOwned = dataAttr(dom, 'confirm-dialog-foreign-move-gesture-still-owned');
    if (foreignMoveGestureStillOwned !== 'true') {
      throw new Error(`expected an unrelated pointer's own idle move to leave a different pointer's own pending gesture latched, got data-confirm-dialog-foreign-move-gesture-still-owned="${foreignMoveGestureStillOwned}"\n${dom}`);
    }
    const owningMoveGestureCleared = dataAttr(dom, 'confirm-dialog-owning-move-gesture-cleared');
    if (owningMoveGestureCleared !== 'true') {
      throw new Error(`expected the owning pointer's own move to still clear its own pending gesture, got data-confirm-dialog-owning-move-gesture-cleared="${owningMoveGestureCleared}"\n${dom}`);
    }
    console.log('PASS: the round-3 recovery branch only clears the owning pointer\'s own gesture, not an unrelated pointer\'s');

    // (2) A chorded-button release (press left on OK, press middle
    // while still held, release left then middle) ends the pointer via
    // the middle button per the Pointer Events spec -- the primary-
    // button-only pointerup listener filters that release out before
    // on_pointer_up ever runs, so ownership must still clear once
    // lostpointercapture fires (the one event that fires unconditionally
    // once capture is genuinely lost, regardless of which button
    // triggered it).
    const chordedBeforeLostCapture = dataAttr(dom, 'confirm-dialog-chorded-release-before-lost-capture-result');
    if (chordedBeforeLostCapture !== '') {
      throw new Error(`expected ownership to still be held right after the filtered-out middle-button release, got data-confirm-dialog-chorded-release-before-lost-capture-result="${chordedBeforeLostCapture}"\n${dom}`);
    }
    const chordedAfterLostCapture = dataAttr(dom, 'confirm-dialog-chorded-release-after-lost-capture-result');
    if (chordedAfterLostCapture !== 'ok') {
      throw new Error(`expected a fresh pointer's press/release on OK to fire "ok" once lostpointercapture clears the chorded release's own stuck ownership, got data-confirm-dialog-chorded-release-after-lost-capture-result="${chordedAfterLostCapture}"\n${dom}`);
    }
    console.log('PASS: lostpointercapture recovers dialog ownership after a chorded-button release the pointerup listener filters out');
  }

  // 26. Review round 11, #385 PR review: `debug_open_confirm_dialog`
  // must center the dialog within the browser window's own currently
  // *visible* region, not this fixture's full (content-driven, taller
  // than the window) canvas height -- a dialog centered against the
  // full canvas can land below the fold with no way to scroll down to
  // it, since the open modal itself blocks wheel/keyboard scrolling. A
  // short `windowSize` so
  // the canvas actually grows past the window, the real repro shape.
  {
    const dom = await dumpDom(chrome, `${base}?testConfirmDialogViewport=1`, { windowSize: '1280,400' });
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testConfirmDialogViewport=1 run did not mount cleanly\n${dom}`);
    }
    const tallerThanWindow = dataAttr(dom, 'confirm-dialog-viewport-canvas-taller-than-window');
    if (tallerThanWindow !== 'true') {
      throw new Error(`expected this fixture's own content to grow the canvas past a 400px-tall window, got data-confirm-dialog-viewport-canvas-taller-than-window="${tallerThanWindow}"\n${dom}`);
    }
    const beforeScroll = dataAttr(dom, 'confirm-dialog-viewport-ok-within-window-before-scroll');
    if (beforeScroll !== 'true') {
      throw new Error(`expected OK to open within the visible window, not centered against the full (taller) canvas, got data-confirm-dialog-viewport-ok-within-window-before-scroll="${beforeScroll}"\n${dom}`);
    }
    const scrolledBy = dataAttr(dom, 'confirm-dialog-viewport-scrolled-by');
    if (scrolledBy !== '200') {
      throw new Error(`expected window.scrollTo(0, 200) to actually scroll the page, got data-confirm-dialog-viewport-scrolled-by="${scrolledBy}"\n${dom}`);
    }
    const afterScroll = dataAttr(dom, 'confirm-dialog-viewport-ok-within-window-after-scroll');
    if (afterScroll !== 'true') {
      throw new Error(`expected OK to still be within the window after scrolling -- the window's own "scroll" listener (recenter_confirm_dialog_on_scroll) must re-center the dialog against the new visible region, got data-confirm-dialog-viewport-ok-within-window-after-scroll="${afterScroll}"\n${dom}`);
    }
    const canvasLocalYAdvanced = dataAttr(dom, 'confirm-dialog-viewport-ok-canvas-local-y-advanced');
    if (canvasLocalYAdvanced !== 'true') {
      throw new Error(`expected ok_rect's own canvas-local y to have actually moved with the scroll (not just coincidentally still read as visible), got data-confirm-dialog-viewport-ok-canvas-local-y-advanced="${canvasLocalYAdvanced}"\n${dom}`);
    }
    console.log('PASS: confirm_dialog centers within the visible window, not the full (taller) canvas, and re-centers there on scroll');
  }

  // 27. Review round 14, #385 PR review: debug_open_confirm_dialog must
  // move real DOM keyboard focus onto the canvas itself, not just render
  // the dialog -- every other ?test*=1 scenario calls canvas.focus()
  // itself before opening a dialog, which would have hidden a missing
  // focus transfer just as well as a working one. This scenario starts
  // with an unrelated <input> focused and never calls canvas.focus() at
  // all, so it can only pass if debug_open_confirm_dialog's own focus
  // transfer is what moved document.activeElement.
  {
    const dom = await dumpDom(chrome, `${base}?testConfirmDialogFocus=1`);
    if (smokeState(dom) !== 'pass') {
      throw new Error(`?testConfirmDialogFocus=1 run did not mount cleanly\n${dom}`);
    }
    const beforeOpen = dataAttr(dom, 'confirm-dialog-focus-active-before-open-was-elsewhere');
    if (beforeOpen !== 'true') {
      throw new Error(`expected the unrelated <input> to genuinely hold focus before the dialog opened, got data-confirm-dialog-focus-active-before-open-was-elsewhere="${beforeOpen}"\n${dom}`);
    }
    const afterOpen = dataAttr(dom, 'confirm-dialog-focus-active-after-open-is-canvas');
    if (afterOpen !== 'true') {
      throw new Error(`expected debug_open_confirm_dialog to move document.activeElement onto the canvas itself, got data-confirm-dialog-focus-active-after-open-is-canvas="${afterOpen}"\n${dom}`);
    }
    const escapeClosed = dataAttr(dom, 'confirm-dialog-focus-escape-closed-is-open');
    if (escapeClosed !== 'false') {
      throw new Error(`expected an Escape dispatched on whichever element is actually focused to reach the canvas and close the dialog, got data-confirm-dialog-focus-escape-closed-is-open="${escapeClosed}"\n${dom}`);
    }
    console.log('PASS: opening the confirm dialog moves real DOM keyboard focus onto the canvas, even when something else was focused first');
  }

  {
    const dom = await dumpDom(chrome, base, {
      exercise: async (cdp) => {
        const { result, exceptionDetails } = await cdp.send('Runtime.evaluate', {
          expression: `import('./pkg-canvas/shadcn_parity.js').then((module) => {
            window.readContextMenu = () => JSON.parse(module.debug_context_menu());
            window.readContextMenuSelections = () => Array.from(module.debug_context_menu_selections());
          })`,
          awaitPromise: true,
        });
        if (exceptionDetails || result.subtype === 'error') {
          throw new Error('could not load the Context Menu smoke hooks');
        }
        const point = await evaluate(cdp, `(() => {
          const menu = readContextMenu();
          const canvas = document.getElementById('mikui-canvas');
          const top = canvas.getBoundingClientRect().top + scrollY;
          window.scrollTo(0, top + menu.y - innerHeight / 2);
          const rect = canvas.getBoundingClientRect();
          return { x: rect.left + menu.x, y: rect.top + menu.y };
        })()`);
        await cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', button: 'right', buttons: 2, clickCount: 1, ...point });
        await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', button: 'right', buttons: 0, clickCount: 1, ...point });
        const expectMenu = async (focused, open) => {
          const menu = await evaluate(cdp, 'readContextMenu()');
          if (menu?.focused !== focused || menu?.open !== open) {
            throw new Error(`expected Context Menu focused=${focused} and open=${open}, got ${JSON.stringify(menu)}`);
          }
        };
        const expectSelections = async (expected) => {
          const selections = await evaluate(cdp, 'readContextMenuSelections()');
          if (JSON.stringify(selections) !== JSON.stringify(expected)) {
            throw new Error(`expected Context Menu selections ${JSON.stringify(expected)}, got ${JSON.stringify(selections)}`);
          }
        };
        const dispatchKey = (type, name, virtualKey, { shift = false, autoRepeat = false } = {}) =>
          cdp.send('Input.dispatchKeyEvent', {
            type, key: name, code: name, windowsVirtualKeyCode: virtualKey,
            modifiers: shift ? 8 : 0, autoRepeat,
          });
        const key = async (name, virtualKey, options) => {
          await dispatchKey('rawKeyDown', name, virtualKey, options);
          await dispatchKey('keyUp', name, virtualKey, options);
        };
        await expectMenu(true, true);
        await key('Tab', 9, { shift: true });
        await expectMenu(false, false);
        await key('Tab', 9);
        await expectMenu(true, false);
        await dispatchKey('rawKeyDown', 'Enter', 13);
        await expectMenu(true, true);
        await dispatchKey('rawKeyDown', 'Enter', 13, { autoRepeat: true });
        await expectMenu(true, true);
        await expectSelections([]);
        await dispatchKey('keyUp', 'Enter', 13);
        await key('ArrowDown', 40);
        await dispatchKey('rawKeyDown', 'Enter', 13);
        await expectMenu(true, false);
        await expectSelections([1]);
        await dispatchKey('rawKeyDown', 'Enter', 13, { autoRepeat: true });
        await dispatchKey('keyUp', 'Enter', 13);
        await expectMenu(true, false);
        await key('F10', 121, { shift: true });
        await expectMenu(true, true);
        await key('Escape', 27);
        await expectMenu(true, false);
        await expectSelections([1]);
      },
    });
    if (smokeState(dom) !== 'pass') throw new Error('Context Menu smoke did not mount');
    console.log('PASS: trusted Context Menu input opens on secondary click and keyboard, resumes Tab order, and selects Paste once with ArrowDown and Enter despite key repeat');
  }

  console.log('\nAll webgpu-smoke checks passed.');
} finally {
  server.close();
}
