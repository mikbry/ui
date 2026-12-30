// #452: isolated, text-free interiors of the pinned button recipes.
// Run with Node 22+, CHROME_BIN and TAILWIND_CLI (the locked 4.1.12 CLI).
// Scratch output stays outside the checkout. Pixels come from screenshots,
// not a reimplementation of CSS alpha compositing. No WASM build required.
import { mkdtempSync, readFileSync, writeFileSync, cpSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';

const here = dirname(fileURLToPath(import.meta.url));
const scratch = mkdtempSync(join(tmpdir(), 'mikui-translucent-'));
const recipes = {
  default: 'bg-primary text-primary-foreground hover:bg-primary/90',
  secondary: 'bg-secondary text-secondary-foreground hover:bg-secondary/80',
  destructive: 'bg-destructive text-white hover:bg-destructive/90 dark:bg-destructive/60',
  ghost: 'hover:bg-accent hover:text-accent-foreground dark:hover:bg-accent/50',
  outline: 'border bg-background hover:bg-accent dark:border-input dark:bg-input/30 dark:hover:bg-input/50',
  input: 'border border-input bg-transparent dark:bg-input/30',
  scrollbar: 'bg-border',
};
cpSync(join(here, 'tokens.css'), join(scratch, 'tokens.css'));
// Resolve Tailwind from its installed directory, while scanning this fixture.
const cli = process.env.TAILWIND_CLI;
if (!cli) throw Error('Set TAILWIND_CLI to the locked @tailwindcss/cli/dist/index.mjs');
assert.equal(JSON.parse(readFileSync(join(dirname(cli), '../package.json'), 'utf8')).version, '4.1.12');
const css = readFileSync(join(here, 'shadcn-source.css'), 'utf8')
  .replace('@import "tailwindcss";', `@import "${join(dirname(cli), '../../../tailwindcss/index.css')}";`)
  .replace('@source "./shadcn.html";', '@source "./audit.html";');
writeFileSync(join(scratch, 'input.css'), css);
writeFileSync(join(scratch, 'audit.html'), `<!doctype html><link rel="stylesheet" href="tokens.css"><link rel="stylesheet" href="output.css">
<style>body{margin:0}button,input,div.sample{position:absolute;left:8px;top:8px;width:112px;height:48px;border-radius:0;box-shadow:none;transition:none;outline:none}</style>
${Object.entries(recipes).map(([name, recipe]) => `<button hidden id="${name}" class="sample ${recipe}"></button>`).join('\n')}`);
execFileSync(process.execPath, [cli, '-i', join(scratch, 'input.css'), '-o', join(scratch, 'output.css')]);
const chrome = spawn(process.env.CHROME_BIN ?? 'chromium', [
  '--headless=new', '--disable-component-update', '--disable-background-networking', '--no-sandbox', '--disable-dev-shm-usage',
  '--force-color-profile=srgb', '--force-device-scale-factor=1',
  '--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4',
  `--user-data-dir=${join(scratch, 'profile')}`, '--remote-debugging-port=0',
  `file://${join(scratch, 'audit.html')}`,
], { stdio: 'ignore' });
let ws;
try {
  let port;
  for (let i = 0; i < 200; i++) {
    try { port = readFileSync(join(scratch, 'profile/DevToolsActivePort'), 'utf8').split('\n')[0]; break; } catch {}
    await new Promise(r => setTimeout(r, 50));
  }
  if (!port) throw Error('Chrome failed to start');
  const pages = await (await fetch(`http://localhost:${port}/json/list`)).json();
  ws = new WebSocket(pages.find(p => p.type === 'page').webSocketDebuggerUrl);
  await new Promise((resolve, reject) => { ws.addEventListener('open', resolve); ws.addEventListener('error', reject); });
  let id = 0;
  const pending = new Map();
  ws.addEventListener('message', e => {
    const m = JSON.parse(e.data);
    if (!pending.has(m.id)) return;
    const {resolve, reject} = pending.get(m.id); pending.delete(m.id);
    if (m.error) reject(Error(m.error.message)); else resolve(m.result);
  });
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    pending.set(++id, {resolve, reject}); ws.send(JSON.stringify({id, method, params}));
  });
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', {expression, returnByValue:true, awaitPromise:true});
    if (r.exceptionDetails) throw Error(JSON.stringify(r.exceptionDetails));
    return r.result.value;
  };
  const rows = [];
  for (let i = 0; i < 200; i++) {
    if (await evaluate("document.readyState === 'complete' && !!document.getElementById('default')")) break;
    if (i === 199) throw Error('Fixture did not load');
    await new Promise(r => setTimeout(r, 50));
  }
  if (!await evaluate("matchMedia('(hover: hover)').matches")) throw Error('A hover-capable pointer is required');
  for (const [theme, backgrounds] of [['light', ['#ffffff', '#f5f5f5']], ['dark', ['#0a0a0a', '#171717']]]) {
    for (const bg of backgrounds) for (const name of Object.keys(recipes)) {
      await evaluate(`document.documentElement.className=${JSON.stringify(theme === 'dark' ? 'dark' : '')}; document.body.style.background=${JSON.stringify(bg)}; document.querySelectorAll('button').forEach(e=>e.hidden=e.id!==${JSON.stringify(name)});`);
      for (const state of ['idle', 'hover', 'held']) {
        await send('Input.dispatchMouseEvent', {type:'mouseMoved', x:state === 'idle' ? 200 : 32, y:32});
        if (state === 'held') await send('Input.dispatchMouseEvent', {type:'mousePressed', x:32, y:32, button:'left', clickCount:1});
        const computed = await evaluate(`({color:getComputedStyle(document.getElementById('${name}')).backgroundColor,hover:document.getElementById('${name}').matches(':hover'),active:document.getElementById('${name}').matches(':active')})`);
        if (computed.hover !== (state !== 'idle') || computed.active !== (state === 'held')) {
          throw Error(`Pointer state did not reach ${state}: ${JSON.stringify(computed)}`);
        }
        const {data} = await send('Page.captureScreenshot', {format:'png', clip:{x:0,y:0,width:64,height:64,scale:1}});
        const {pixel, backdropPixel} = await evaluate(`(async()=>{const i=new Image();i.src='data:image/png;base64,${data}';await i.decode();const c=document.createElement('canvas');c.width=c.height=64;const x=c.getContext('2d');x.drawImage(i,0,0);return {pixel:[...x.getImageData(32,32,1,1).data],backdropPixel:[...x.getImageData(0,0,1,1).data]}})()`);
        const backgroundByte = Number.parseInt(bg.slice(1, 3), 16);
        assert.deepEqual(backdropPixel, [backgroundByte, backgroundByte, backgroundByte, 255]);
        if (name === 'secondary') {
          const idle = theme === 'light' ? 245 : 38;
          const hover = {'#ffffff':247, '#f5f5f5':245, '#0a0a0a':32, '#171717':34}[bg];
          const expected = state === 'idle' ? idle : hover;
          assert.deepEqual(pixel, [expected, expected, expected, 255], `${theme}/${bg}/${name}/${state}`);
        }
        rows.push({theme,bg,name,state,...computed,pixel,backdropPixel});
        if (state === 'held') await send('Input.dispatchMouseEvent', {type:'mouseReleased', x:32,y:32,button:'left',clickCount:1});
      }
    }
  }
  console.log(JSON.stringify(rows, null, 2));
} finally {
  ws?.close(); chrome.kill();
}
