// Starts headless Chrome for the browser checks and ends it again. Importing it
// does nothing else, so that any script can use it.
import { existsSync, mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn } from 'node:child_process';

const here = resolve(fileURLToPath(import.meta.url), '..');
const STDERR_LIMIT = 16 * 1024;
// When both starts fail, one error holds both and must stay short.
const STDERR_LIMIT_OF_TWO = 7 * 1024;

// Chrome ran out of time before DevTools was usable. Only this is worth a second
// start: anything else is a fault that another start could hide.
class StartTimeout extends Error {
  constructor(message, missing) {
    super(message);
    this.missing = missing;
  }
}

export function raceTimeout(promise, ms, message, error = () => new Error(message)) {
  let timer;
  const timeout = new Promise((_resolve, reject) => {
    timer = setTimeout(() => reject(error()), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

function readDevToolsPort(userDataDir) {
  const file = join(userDataDir, 'DevToolsActivePort');
  if (!existsSync(file)) return null;
  const parsed = Number(readFileSync(file, 'utf8').split('\n', 1)[0]);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
}

async function waitForDevToolsPort(userDataDir, started, timeoutMs, checkChild) {
  const deadline = started + timeoutMs;
  while (Date.now() < deadline) {
    checkChild();
    const found = readDevToolsPort(userDataDir);
    if (found !== null) return found;
    await new Promise((r) => setTimeout(r, 50));
  }
  checkChild();
  const within = `within ${timeoutMs / 1000}s`;
  throw new StartTimeout(`Chrome never wrote DevToolsActivePort ${within}`, `no DevTools port ${within}`);
}

async function openPage(cdpPort, signal) {
  const list = await (await fetch(`http://127.0.0.1:${cdpPort}/json/list`, { signal })).json();
  const page = list.find((target) => target.type === 'page');
  if (!page) throw new Error(`no page target: ${JSON.stringify(list)}`);
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  const abort = () => ws.close();
  signal.addEventListener('abort', abort, { once: true });
  try {
    signal.throwIfAborted();
    await new Promise((resolve_, reject) => {
      ws.addEventListener('open', resolve_, { once: true });
      ws.addEventListener('error', () => reject(new Error('CDP WebSocket error')), { once: true });
      ws.addEventListener('close', () => reject(new Error('CDP WebSocket closed before opening')), { once: true });
    });
  } catch (error) {
    ws.close();
    throw error;
  } finally { signal.removeEventListener('abort', abort); }
  return ws;
}

// One attempt, with its own profile and watcher. Resolves to `{ browser }`, or to
// `{ failed }` once everything it started is gone again.
async function startOnce({ chrome, args: flags, portMs, prefix }) {
  const userDataDir = mkdtempSync(prefix);
  // Not about:blank: Chrome then focuses its address bar, and a page opened
  // later gets no focus events.
  // Downloads of the component and extension updaters are cut off when the
  // browser is ended, and leave files in the temp folder.
  const args = [`--user-data-dir=${userDataDir}`, '--disable-component-update',
    '--disable-background-networking', ...flags, 'data:text/html,'];
  const started = Date.now();
  // Ends the browser and removes the folder if this script goes first. It must
  // outlive us, so it has its own process group and, as the shell ends at once,
  // is no descendant of ours. The pipe is not its stdin here: Node closes that
  // one when the shell ends.
  const watcher = spawn('/bin/sh', ['-c', '"$0" "$1" "$2" <&3 3<&- &',
    process.execPath, join(here, 'browser-watcher.mjs'), userDataDir],
    { detached: true, stdio: ['ignore', 'ignore', 'ignore', 'pipe'] });
  const lifeline = watcher.stdio[3];
  watcher.on('error', error => { console.error(`browser watcher: ${error.message}`); });
  lifeline.on('error', () => {});
  watcher.unref();
  lifeline.unref();
  // Drain stderr, retaining only a bounded tail. Ignore unused stdout so a
  // noisy browser cannot block on a full pipe before opening DevTools.
  const child = spawn(chrome, args, { stdio: ['ignore', 'ignore', 'pipe'] });
  if (child.pid) lifeline.write(String(child.pid));
  let stderr = Buffer.alloc(0), stderrBytes = 0, launchError;
  child.stderr.on('data', chunk => {
    stderrBytes += chunk.length;
    stderr = Buffer.concat([stderr, chunk]).subarray(-STDERR_LIMIT);
  });
  child.on('error', error => { launchError = error; });
  // close also fires after a failed spawn (which has no exit event).
  const closed = new Promise(done => child.once('close', done));
  const stopped = new Promise(done => {
    child.once('exit', done);
    child.once('error', done);
  });
  const checkChild = () => {
    if (launchError) throw new Error(`Chrome spawn failed: ${launchError.message}`);
    if (child.exitCode !== null || child.signalCode !== null) throw new Error('Chrome exited before CDP was ready');
  };
  const diagnostics = (limit = STDERR_LIMIT) => `Chrome ${JSON.stringify(chrome)} ${JSON.stringify(args)}\n` +
    `elapsed=${Date.now() - started}ms pid=${child.pid ?? '(none)'} exitCode=${child.exitCode} signal=${child.signalCode}\n` +
    `stderr${stderrBytes > limit ? ` (last ${limit} of ${stderrBytes} bytes)` : ''}:\n${stderr.subarray(-limit).toString('utf8') || '(empty)'}`;
  let ws;
  // `closeBrowser`, if given, asks the browser to end itself over CDP.
  const stop = async closeBrowser => {
    try {
      // Let Chrome release its GPU/profile through CDP before falling back
      // to OS signals (which some restricted local runners disallow).
      if (closeBrowser) {
        try { await raceTimeout(closeBrowser(), 5000, 'browser close timed out'); } catch { /* signal fallback below */ }
        if (child.exitCode === null && child.signalCode === null) {
          await new Promise(resolveExit => {
            const timer = setTimeout(resolveExit, 5000);
            child.once('exit', () => { clearTimeout(timer); resolveExit(); });
          });
        }
      }
      ws?.close();
      if (child.pid && child.exitCode === null && child.signalCode === null) {
        child.kill();
        const forceKill = setTimeout(() => child.kill('SIGKILL'), 3000);
        try { await raceTimeout(stopped, 5000, `Chrome did not exit after signals\n${diagnostics()}`); }
        finally { clearTimeout(forceKill); }
      }
    } finally {
      // exit does not imply close: a descendant can retain Chrome's stderr.
      // Bound the final drain, then release our pipe without signalling any
      // descendant or process group. Cleanup also runs after a signal timeout.
      try { await raceTimeout(closed, 1000, 'Chrome stderr drain timed out'); }
      catch {
        child.stderr.destroy();
        child.unref();
      }
      finally {
        // Chrome's helper processes can still write to the profile for a moment.
        for (let attempt = 1; ; attempt++) {
          try { rmSync(userDataDir, { recursive: true, force: true }); break; } catch (err) {
            if ((err.code !== 'ENOTEMPTY' && err.code !== 'EBUSY') || attempt >= 10) throw err;
            await new Promise((r) => setTimeout(r, 200));
          }
        }
        // Not reached if the clean-up above failed: the watcher then finishes
        // it when this script ends.
        lifeline.end();
      }
    }
  };
  const connection = new AbortController();
  try {
    const cdpPort = await waitForDevToolsPort(userDataDir, started, portMs, checkChild);
    ws = await raceTimeout(Promise.race([
      openPage(cdpPort, connection.signal),
      stopped.then(() => { checkChild(); throw new Error('Chrome stopped before CDP was ready'); }),
    ]), 10000, undefined,
    () => new StartTimeout('could not open a CDP WebSocket within 10s', 'no CDP WebSocket within 10s'));
  } catch (error) {
    connection.abort();
    // A broken CDP socket can precede Node's exit/close events. Allow a
    // bounded drain of process status and stderr before taking the snapshot.
    await raceTimeout(closed, 100, 'diagnostic drain timed out').catch(() => {});
    try { checkChild(); } catch (childError) { error = childError; }
    // Written now: stopping changes the exit status.
    const failed = {
      cause: error,
      report: `${error.message}\n${diagnostics()}`,
      shortReport: `${error.message}\n${diagnostics(STDERR_LIMIT_OF_TWO)}`,
    };
    try {
      await stop();
      // A refused signal ends the wait in stop() too.
      if (child.pid && child.exitCode === null && child.signalCode === null) throw new Error('Chrome is still running');
    } catch (stopError) {
      // No second start beside a browser that is still there.
      failed.cause = stopError;
      failed.report += `\nThe browser could not be stopped: ${stopError.message}`;
    }
    return { failed };
  } finally { connection.abort(); }
  return { browser: { ws, child, stop, diagnostics, stderr: () => stderr.toString('utf8') } };
}

/**
 * Starts `chrome` with `args` on an empty page, with a fresh profile folder named after
 * `prefix`. Resolves to the open WebSocket of its page, the child and `stop`.
 * A start that runs out of time is stopped completely and tried once more, each
 * attempt with `portMs` for the DevTools port. The caller opens its own page
 * afterwards, so that a page which hangs the browser is never started again.
 */
export async function startBrowser(options) {
  const first = await startOnce(options);
  if (first.browser) return first.browser;
  const { cause } = first.failed;
  if (!(cause instanceof StartTimeout)) throw new Error(first.failed.report, { cause });
  console.error(`browser start: ${cause.missing}; stopped, starting once more`);
  const started = Date.now();
  const second = await startOnce(options);
  if (second.browser) {
    console.error(`browser start: the second start took ${Date.now() - started}ms`);
    return second.browser;
  }
  throw new Error(`Chrome failed to start twice\nFirst start: ${first.failed.shortReport}\n` +
    `Second start: ${second.failed.shortReport}`);
}
