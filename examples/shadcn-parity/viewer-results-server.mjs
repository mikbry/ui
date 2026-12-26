// The server of the two checks of #1334: the viewer as it is, with stubs for the
// panes and the given files in place of every file that results come from.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('.', import.meta.url));
const types = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.mjs': 'text/javascript', '.json': 'application/json', '.png': 'image/png', '.ttf': 'font/ttf' };
const SUBSTITUTED = /^(viewer-comparison\.json|viewer-lock\.json|viewer-stand-ins\.json|pkg\/build-stamp\.json|dist\/viewer-comparison\/.*)$/;
const PANES = ['mikui.html', 'webgpu.html', 'viewer-reference/index.html'];
const STUB = '<!doctype html><html data-smoke="pass"><body></body></html>';

/**
 * `file(name)` gives the bytes, text or object (sent as JSON) of a substituted
 * file, or nothing for a 404. The build stamp of this build is kept when `stamp`.
 * With `build`, the page runs from `dist/b/<build>/`, as after `build.sh`.
 */
export async function serve(file, { stamp = false, build = null } = {}) {
  const requested = [];
  const server = createServer(async (request, response) => {
    const path = decodeURIComponent(new URL(request.url, 'http://localhost').pathname).slice(1);
    const name = build ? path.replace(`dist/b/${build}/`, '') : path;
    const send = (body, type) => response.writeHead(200, { 'Content-Type': type }).end(body);
    requested.push(request.url);
    try {
      if (PANES.includes(name)) return send(STUB, 'text/html');
      // Unstamped files, whatever was built here.
      if (name === 'dist/build.json') return build ? send(JSON.stringify({ stamp: build }), 'application/json') : response.writeHead(404).end();
      let body;
      if (SUBSTITUTED.test(name) && !(stamp && name === 'pkg/build-stamp.json')) body = await file(name) ?? (name === 'viewer-stand-ins.json' ? { examples: {} } : undefined);
      else {
        assert.ok(!name.includes('..'));
        body = await readFile(join(root, name));
      }
      assert.ok(body !== undefined);
      return send(typeof body === 'string' || Buffer.isBuffer(body) ? body : JSON.stringify(body), types[extname(name)] ?? 'application/octet-stream');
    } catch {
      response.writeHead(404).end('not found');
    }
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  return { base: `http://127.0.0.1:${server.address().port}`, requested, close: () => { server.closeAllConnections(); server.close(); } };
}
