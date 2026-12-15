// Exercise the real page's readiness gate, including mounts later than the
// CDP harness's 500ms settling wait. Faults affect only this test server.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname } from 'node:path';
import { withPage, evaluate, closeServer } from './measure-input-text.mjs';

const mime = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.mjs': 'text/javascript', '.woff2': 'font/woff2' };
const delayMs = 1500;
const server = createServer(async (req, res) => {
  try {
    const [scenario, ...parts] = new URL(req.url, 'http://localhost').pathname.slice(1).split('/');
    const path = parts.join('/');
    let body = await readFile(new URL(`./${path}`, import.meta.url));
    if (path === 'dist/checkbox-reference.js') {
      if (scenario === 'missing') { res.writeHead(404); res.end(); return; }
      if (scenario === 'late') await new Promise(done => setTimeout(done, delayMs));
      if (scenario === 'failure') body = 'throw Error("reference module failed");';
      if (scenario === 'absent') body = 'export function mountCheckboxReference() { return new Promise(() => {}); }';
      if (scenario === 'blank') body = 'export function mountCheckboxReference() { return Promise.resolve(); }';
    }
    res.writeHead(200, { 'Content-Type': mime[extname(path)] ?? 'application/octet-stream' });
    res.end(body);
  } catch { res.writeHead(404); res.end(); }
});
await new Promise(done => server.listen(0, '127.0.0.1', done));
try {
  for (const scenario of ['late', 'missing', 'failure', 'absent', 'blank']) {
    const start = performance.now();
    // The late-mount case is the CI job's first real Chrome launch.
    const page = withPage(`http://127.0.0.1:${server.address().port}/${scenario}/shadcn.html`, async cdp => {
      assert.equal(scenario, 'late', `${scenario} must never report a passing blank reference`);
      assert.deepEqual(await evaluate(cdp, `[...document.querySelectorAll('#checkbox-reference [data-slot=checkbox]')]
        .map(e => [e.getAttribute('aria-checked'), e.disabled, e.getBoundingClientRect().width > 0])`),
      [['false', false, true], ['true', false, true], ['mixed', false, true], ['false', true, true]]);
    }, { coldStart: scenario === 'late' });
    if (scenario === 'late') {
      await page;
      assert(performance.now() - start >= delayMs, 'wait for the actual late React commit');
    } else {
      // "got fail", rather than a harness timeout with no data-smoke, proves
      // the page's bounded gate itself rejected and entered its failure path.
      await assert.rejects(page, /data-smoke never reached "pass" \(got fail\)/);
    }
    console.log(`PASS Checkbox reference ${scenario} (${Math.round(performance.now() - start)}ms)`);
  }
} finally {
  server.close();
  closeServer();
}
