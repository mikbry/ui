// Ends one browser and removes its profile folder once the script that
// launched it is gone (#1367). `withPage` in measure-input-text.mjs starts it.
//
// It waits for its stdin to close. The system closes that pipe however the
// script ends, SIGKILL included, which no handler inside the script can see.
//
// Usage: node browser-watcher.mjs <profile folder>, the browser's pid on stdin.
import { execFileSync } from 'node:child_process';
import { existsSync, rmSync } from 'node:fs';

const profile = process.argv[2];
// A signal meant for the script and its children must not end the watcher first.
for (const signal of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(signal, () => {});

let input = '';
process.stdin.on('data', chunk => { input += chunk; });
process.stdin.on('error', () => {});
await new Promise(done => process.stdin.once('end', done).once('close', done));

const pid = Number(input);
const pause = ms => new Promise(done => setTimeout(done, ms));
// The pid can belong to another process by now: only a command line with this
// very profile folder is our browser. `ps` exits with 1 when there is no such
// process; any other failure says nothing, so ask again.
async function running() {
  if (!pid) return false;
  for (let attempt = 0; attempt < 50; attempt++) {
    try {
      return execFileSync('ps', ['-ww', '-o', 'command=', '-p', String(pid)], { encoding: 'utf8' })
        .includes(`--user-data-dir=${profile}`);
    } catch (error) { if (error.status === 1) return false; }
    await pause(200);
  }
  // Leave the folder to a browser that may still use it.
  process.exit(1);
}
async function end(signal, ms) {
  if (!await running()) return;
  try { process.kill(pid, signal); } catch { /* already gone */ }
  const deadline = Date.now() + ms;
  while (await running() && Date.now() < deadline) await pause(100);
}
await end('SIGTERM', 3000);
await end('SIGKILL', 3000);

// The browser's helper processes end a moment later and can still write.
for (let attempt = 0; attempt < 20 && existsSync(profile); attempt++) {
  try { rmSync(profile, { recursive: true, force: true }); } catch { /* try again */ }
  await pause(200);
}
