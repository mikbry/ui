// Node 22+, no dependencies. JSON stdout; all files served from this checkout.
import { createServer } from 'node:http';
import { readFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';
import assert from 'node:assert/strict';
import { cases } from './model.mjs';

const root = new URL('../../../', import.meta.url);
const files = new Map([
  ['/', new URL('browser.html', import.meta.url)],
  ...['browser.mjs', 'model.mjs'].map(p => [`/${p}`, new URL(p, import.meta.url)]),
  ['/ui.wgsl', new URL('crates/wgpu/src/render/ui_triangles.wgsl', root)],
  ['/present.wgsl', new URL('crates/wgpu/src/render/present.wgsl', root)],
]);
const server = createServer(async (req, res) => {
  try {
    const file = files.get(new URL(req.url, 'http://localhost').pathname);
    if (!file) { res.writeHead(404).end(); return; }
    res.setHeader('Content-Type', file.pathname.endsWith('.mjs') ? 'text/javascript' : file.pathname.endsWith('.html') ? 'text/html' : 'text/plain');
    res.end(await readFile(file));
  } catch { res.writeHead(500).end(); }
});

// Chrome's screenshot is an actual DOM compositor readback. A 1x1 PNG has
// zero left/up predictors under every PNG filter; do not sample computed CSS.
function pixel(png) {
  const b = Buffer.from(png, 'base64');
  assert.equal(b.readUInt32BE(16), 1); assert.equal(b.readUInt32BE(20), 1);
  assert.equal(b[24], 8);
  assert.ok([2, 6].includes(b[25]), 'RGB or RGBA PNG required');
  assert.equal(b[28], 0, 'noninterlaced PNG required');
  const chunks = [];
  for (let offset = 8; offset < b.length;) {
    const length = b.readUInt32BE(offset);
    if (b.toString('ascii', offset + 4, offset + 8) === 'IDAT') chunks.push(b.subarray(offset + 8, offset + 8 + length));
    offset += length + 12;
  }
  const row = inflateSync(Buffer.concat(chunks));
  assert.ok(row[0] <= 4);
  return [row[1], row[2], row[3], b[25] === 6 ? row[4] : 255];
}

await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const generated = new URL('target/', root);
await mkdir(generated, { recursive: true });
const profile = await mkdtemp(fileURLToPath(new URL('precision-464-chrome-', generated)));
const chrome = process.env.CHROME_BIN ?? (process.platform === 'darwin' ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
let stderr = '', failure, ws;
const child = spawn(chrome, ['--headless=new', '--disable-component-update', '--disable-background-networking', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--force-device-scale-factor=1', '--force-color-profile=srgb', '--window-size=800,600', ...(process.env.CHROME_EXTRA_ARGS ?? '').split(/\s+/).filter(Boolean), 'about:blank']);
child.stderr.on('data', data => { stderr = (stderr + data).slice(-4000); });
child.on('error', error => { failure = error; });
child.on('exit', (code, signal) => { failure = new Error(`Chrome exited: ${code ?? signal}\n${stderr}`); });
const deadline = Date.now() + 45000;
let timer;
try {
  let port;
  while (Date.now() < deadline) {
    if (failure) throw failure;
    try { port = Number((await readFile(`${profile}/DevToolsActivePort`, 'utf8')).split('\n')[0]); } catch {}
    if (port) break;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  if (!port) throw new Error(`Chrome did not start\n${stderr}`);
  const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  ws = new WebSocket(pages.find(p => p.type === 'page').webSocketDebuggerUrl);
  await new Promise((resolve, reject) => { ws.addEventListener('open', resolve, { once: true }); ws.addEventListener('error', reject, { once: true }); });
  let next = 0;
  const pending = new Map();
  ws.addEventListener('message', e => {
    const msg = JSON.parse(e.data), p = pending.get(msg.id);
    if (!p) return;
    pending.delete(msg.id);
    if (msg.error) p.reject(new Error(msg.error.message)); else p.resolve(msg.result);
  });
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++next; pending.set(id, { resolve, reject }); ws.send(JSON.stringify({ id, method, params }));
  });
  timer = setTimeout(() => { for (const p of pending.values()) p.reject(new Error('CDP study timed out')); ws.close(); }, 45000);
  await send('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/` });
  while (true) {
    if (Date.now() > deadline) throw new Error('Page did not initialize');
    const r = await send('Runtime.evaluate', { expression: '!!window.study', returnByValue: true });
    if (r.result.value) break;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  const r = await send('Runtime.evaluate', { expression: 'window.study', awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails));
  const measured = r.result.value;
  const dom = [];
  for (const [index, c] of cases.entries()) {
    const pixels = [];
    for (const x of [8, 24, 40]) {
      const shot = await send('Page.captureScreenshot', { format: 'png', clip: { x, y: index * 16 + 8, width: 1, height: 1, scale: 1 } });
      pixels.push(pixel(shot.data));
    }
    dom.push({ name: c.name, pixels });
  }
  // Distinguish the three contracts using real bytes; models aren't results.
  for (const row of measured.results) {
    const [page, overlay, card] = row.pixels.map(p => p[0]);
    assert.ok(row.pixels.every(p => p[3] === 255));
    if (!row.direct && row.name === 'black-10pct') {
      if (row.format === 'rgba8unorm') assert.equal(page, overlay);
      else assert.ok(overlay < page);
    }
    if (!row.direct && row.format !== 'rgba8unorm' && row.name === 'white-css-03') assert.ok(page < overlay && overlay < card);
    if (row.direct) {
      const expected = dom.find(d => d.name === row.name).pixels;
      for (let i = 0; i < 3; i++) assert.ok(Math.abs(row.pixels[i][0] - expected[i][0]) <= 1, 'direct encoded blend must agree with DOM');
    }
  }
  console.log(JSON.stringify({ ...measured, dom }, null, 2));
} finally {
  clearTimeout(timer); ws?.close(); child.kill(); server.close();
  // Only this runner's disposable Chrome profile is removed.
  await rm(profile, { recursive: true, force: true, maxRetries: 3 });
}
