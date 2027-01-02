// Starts Chrome until a fresh one gets a WebGPU adapter at its first request.
// On a new CI machine the first start of the pinned Chrome gets none, and the
// first WebGPU check of the job would fail (#1378). Why is not known. CI runs
// this once in a job, after the build is there. It changes no check.
//   node webgpu-warm-up.mjs
import { createServer } from 'node:http';
import { pathToFileURL } from 'node:url';
import { ENVIRONMENTS } from './checks.mjs';

// A later start gets none in rare cases too, with every Chrome.
export const ATTEMPTS = 5;

/** `firstRequest` starts a browser of its own, asks once, and gives the adapter or null. */
export async function warmUp(firstRequest, log = console.log) {
  for (let attempt = 1; attempt <= ATTEMPTS; attempt++) {
    let adapter = null, reason = '';
    try { adapter = await firstRequest(); } catch (error) { reason = `: ${error.message}`; }
    log(`Start ${attempt} of Chrome: ${adapter ? `WebGPU adapter ${adapter}` : `no WebGPU adapter${reason}`}`);
    if (adapter) return true;
  }
  log(`::error::Chrome got no WebGPU adapter in ${ATTEMPTS} starts`);
  return false;
}

const PAGE = `<!doctype html><script type="module">
const adapter = await navigator.gpu?.requestAdapter().catch(() => null);
window.adapter = adapter ? adapter.info.vendor + ' ' + adapter.info.architecture : null;
document.documentElement.dataset.smoke = 'pass';
</script>`;

async function main() {
  // Read when the module below loads. As in `run-checks.mjs`, for CI only.
  if (process.env.CI === 'true') Object.assign(process.env, ENVIRONMENTS.webgpu.browser);
  const { closeServer, evaluate, withPage } = await import('./measure-input-text.mjs');
  const server = createServer((_, response) => response.setHeader('content-type', 'text/html').end(PAGE));
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const url = `http://127.0.0.1:${server.address().port}/`;
  try {
    if (!await warmUp(() => withPage(url, cdp => evaluate(cdp, 'window.adapter'), { coldStart: true }))) process.exitCode = 1;
  } finally {
    server.closeAllConnections();
    server.close();
    await closeServer();
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) await main();
