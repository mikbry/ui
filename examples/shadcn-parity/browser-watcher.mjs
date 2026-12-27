// Ends one browser with its helper processes and removes its profile folder once the script that
// launched it is gone (#1367). start-browser.mjs starts it.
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
// The browser and its helper processes, which can outlive it. The pid can
// belong to another process by now: only a command line with this very profile
// folder is ours. A failing `ps` says nothing, so ask again.
async function running() {
  for (let attempt = 0; attempt < 50; attempt++) {
    try {
      return execFileSync('ps', ['-A', '-ww', '-o', 'pid=,stat=,command='], { encoding: 'utf8', maxBuffer: 1 << 26 })
        .split('\n').map(line => /^\s*(\d+)\s+(\S+)\s+(.*)$/.exec(line))
        .filter(row => row && Number(row[1]) !== process.pid && !row[2].startsWith('Z')
          && row[3].includes(`--user-data-dir=${profile}`))
        .map(row => Number(row[1]));
    } catch { await pause(200); }
  }
  // Leave the folder to a browser that may still use it.
  process.exit(1);
}
async function end(signal, ms, chosen) {
  const deadline = Date.now() + ms;
  const told = new Set();
  for (;;) {
    const left = (await running()).filter(chosen);
    // Also one that has started since.
    for (const each of left.filter(each => !told.has(each))) {
      told.add(each);
      try { process.kill(each, signal); } catch { /* already gone */ }
    }
    if (!left.length || Date.now() >= deadline) return;
    await pause(100);
  }
}
// The browser ends its helpers itself when it can.
await end('SIGTERM', 3000, each => each === pid);
await end('SIGKILL', 3000, () => true);

// A process that has just ended can still have written.
for (let attempt = 0; attempt < 20 && existsSync(profile); attempt++) {
  try { rmSync(profile, { recursive: true, force: true }); } catch { /* try again */ }
  await pause(200);
}
