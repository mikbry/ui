// Isolated #583 browser evidence. Build the WASM package into
// target/aspect-ratio-pkg first; no npm install or shared parity files needed.
import { createServer } from 'node:http';
import { readFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { resolve, extname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn } from 'node:child_process';

const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target');
await mkdir(resolve(target, 'tmp'), { recursive: true });
const profile = await mkdtemp(resolve(target, 'tmp/aspect-ratio-chrome-'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://localhost');
    const file = url.pathname.startsWith('/pkg/')
      ? resolve(target, 'aspect-ratio-pkg', url.pathname.split('/').pop())
      : resolve(root, 'examples/web-recipe-smoke/aspect-ratio.html');
    response.setHeader('Content-Type', extname(file) === '.wasm' ? 'application/wasm'
      : extname(file) === '.js' ? 'text/javascript' : 'text/html');
    response.end(await readFile(file));
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const url = `http://127.0.0.1:${server.address().port}/aspect-ratio.html`;
const args = ['--headless=new', '--disable-component-update', '--disable-background-networking', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
  `--user-data-dir=${profile}`, '--window-size=760,1200', '--virtual-time-budget=10000'];
const run = extra => new Promise((resolve, reject) => {
  const child = spawn(chrome, [...args, ...extra, url], { timeout: 60000 });
  let output = '', errors = '';
  child.stdout.on('data', data => { output += data; });
  child.stderr.on('data', data => { errors += data; });
  child.on('error', reject);
  child.on('exit', code => code === 0 ? resolve(output) : reject(new Error(`Chrome ${code}: ${errors}`)));
});
try {
  const dom = await run(['--dump-dom']);
  await writeFile(resolve(target, 'aspect-ratio-dom.html'), dom);
  if (!/<pre id="result">PASS:/.test(dom)) throw new Error(`Parity failed; inspect target/aspect-ratio-dom.html`);
  await run([`--screenshot=${resolve(target, 'aspect-ratio-browser.png')}`]);
  console.log('PASS: reference geometry, resize, overflow, child activation; target/aspect-ratio-browser.png');
} finally {
  server.close();
  await rm(profile, { recursive: true, force: true });
}
