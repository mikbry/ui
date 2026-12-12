// Node 22+. Requires CHROME_BIN, TAILWIND_CLI (locked 4.1.12), and ./pkg/.
// Every measured byte comes from a real Chromium screenshot, including WebGPU.
import { mkdtempSync, readFileSync, writeFileSync, cpSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';

const here = dirname(fileURLToPath(import.meta.url));
const scratch = mkdtempSync(join(tmpdir(), 'scrollbar-track-audit-'));
const cli = process.env.TAILWIND_CLI;
assert.equal(JSON.parse(readFileSync(join(dirname(cli), '../package.json'))).version, '4.1.12');
// Exact vertical ScrollBar classes, independently checked at the fixture pin.
const source = 'https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/scroll-area.tsx';
const recipe = 'flex touch-none p-px transition-colors select-none h-full w-2.5 border-l border-l-transparent';
const thumbRecipe = 'relative flex-1 rounded-full bg-border';
cpSync(join(here, '../shadcn-parity/tokens.css'), join(scratch, 'tokens.css'));
cpSync(join(here, 'pkg'), join(scratch, 'pkg'), {recursive:true});
const css = readFileSync(join(here, '../shadcn-parity/shadcn-source.css'), 'utf8')
  .replace('@import "tailwindcss";', `@import "${join(dirname(cli), '../../../tailwindcss/index.css')}";`)
  .replace('@source "./shadcn.html";', '@source "./index.html";');
writeFileSync(join(scratch, 'input.css'), css);
writeFileSync(join(scratch, 'index.html'), `<!doctype html><link rel="stylesheet" href="tokens.css"><link rel="stylesheet" href="output.css">
<style>body{margin:0}.usage{position:absolute;left:24px;top:8px;width:10px;height:48px}#thumb{height:24px}canvas{position:absolute;left:0;top:0;width:128px;height:64px}</style>
<div id="reference" class="usage"><div id="track" data-slot="scroll-area-scrollbar" data-orientation="vertical" class="${recipe}"><div id="thumb" data-slot="scroll-area-thumb" class="${thumbRecipe}"></div></div></div><canvas id="gpu" hidden></canvas>
<script type="module">import init, {paint} from './pkg/scrollbar_track_audit.js'; await init(); window.paint=paint;</script>`);
execFileSync(process.execPath, [cli, '-i', join(scratch, 'input.css'), '-o', join(scratch, 'output.css')]);
const server = createServer((req,res)=>{
  const path = new URL(req.url, 'http://localhost').pathname;
  if (path.includes('..')) {res.writeHead(400).end();return;}
  try {
    res.setHeader('Content-Type', path.endsWith('.wasm') ? 'application/wasm' : path.endsWith('.js') ? 'text/javascript' : path.endsWith('.css') ? 'text/css' : 'text/html');
    res.end(readFileSync(join(scratch, path === '/' ? 'index.html' : path)));
  } catch {res.writeHead(404).end();}
});
await new Promise(r=>server.listen(0,'127.0.0.1',r));
const chrome = spawn(process.env.CHROME_BIN, [
  '--headless=new','--no-sandbox','--force-color-profile=srgb','--force-device-scale-factor=1',
  '--enable-unsafe-webgpu','--use-angle=swiftshader','--enable-unsafe-swiftshader',
  ...(process.env.CHROME_EXTRA_ARGS ?? '').split(/\s+/).filter(Boolean),
  `--user-data-dir=${join(scratch,'profile')}`,'--remote-debugging-port=0',
  `http://127.0.0.1:${server.address().port}/`,
], {stdio:['ignore','ignore','pipe']});
let stderr=''; chrome.stderr.on('data',d=>stderr+=d);
chrome.on('error',e=>stderr+=String(e));
let ws;
let closeBrowser=()=>Promise.resolve();
try {
  let port;
  for(let i=0;i<200;i++) {
    try {port=readFileSync(join(scratch,'profile/DevToolsActivePort'),'utf8').split('\n')[0];break;} catch {}
    await new Promise(r=>setTimeout(r,50));
  }
  assert.ok(port, `Chrome startup failed: ${stderr}`);
  const pages=await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  ws=new WebSocket(pages.find(p=>p.type==='page').webSocketDebuggerUrl);
  await new Promise((resolve,reject)=>{ws.addEventListener('open',resolve);ws.addEventListener('error',reject);});
  let id=0; const pending=new Map();
  ws.addEventListener('message',e=>{
    const m=JSON.parse(e.data);if(!pending.has(m.id))return;
    const {resolve,reject}=pending.get(m.id);pending.delete(m.id);
    if(m.error)reject(Error(m.error.message));else resolve(m.result);
  });
  const send=(method,params={})=>new Promise((resolve,reject)=>{
    pending.set(++id,{resolve,reject});ws.send(JSON.stringify({id,method,params}));
  });
  closeBrowser=()=>send('Browser.close');
  const evaluate=async expression=>{
    const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});
    assert.ok(!r.exceptionDetails,JSON.stringify(r.exceptionDetails));return r.result.value;
  };
  for(let i=0;i<400;i++) {
    if(await evaluate('!!window.paint'))break;
    assert.notEqual(i,399,'WASM fixture failed to initialize');
    await new Promise(r=>setTimeout(r,50));
  }
  const rows=[];
  for(const [dark,background] of [[false,255],[false,245],[true,10],[true,23]]) {
    await evaluate(`document.documentElement.className=${JSON.stringify(dark?'dark':'')};document.body.style.background='rgb(${background},${background},${background})';gpu.hidden=true;reference.hidden=false;`);
    const computed=await evaluate(`(()=>{const s=getComputedStyle(track),r=track.getBoundingClientRect();return {fill:s.backgroundColor,border:s.borderLeftColor,rect:[r.x,r.y,r.width,r.height],deviceScale:devicePixelRatio}})()`);
    assert.equal(computed.fill,'rgba(0, 0, 0, 0)');
    assert.equal(computed.border,'rgba(0, 0, 0, 0)');
    assert.deepEqual(computed.rect,[24,8,10,48]);assert.equal(computed.deviceScale,1);
    const shots={};
    for(const kind of ['dom','canvas','control']) {
      let adapter;
      if(kind!=='dom') {
        adapter=await evaluate(`reference.hidden=true;gpu.hidden=false;window.paint(gpu,${dark},${background},${kind==='canvas'})`);
        await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
      }
      const {data}=await send('Page.captureScreenshot',{format:'png',clip:{x:0,y:0,width:128,height:64,scale:1}});
      const pixels=await evaluate(`(async()=>{const i=new Image();i.src='data:image/png;base64,${data}';await i.decode();const c=document.createElement('canvas');c.width=128;c.height=64;const x=c.getContext('2d');x.drawImage(i,0,0);return {pixel:[...x.getImageData(29,44,1,1).data],secondPixel:[...x.getImageData(29,50,1,1).data],backdropPixel:[...x.getImageData(0,0,1,1).data]}})()`);
      for(const pixel of Object.values(pixels)) assert.deepEqual(pixel,[background,background,background,255]);
      const png=Buffer.from(data,'base64');shots[kind]=png;
      const screenshot=`${dark?'dark':'light'}-${background}-${kind}.png`;
      writeFileSync(join(scratch,screenshot),png);
      rows.push({dark,background,kind,...pixels,screenshot,sha256:createHash('sha256').update(png).digest('hex'),...(kind==='dom'?{computed}:{adapter})});
    }
    assert.ok(shots.canvas.equals(shots.control),'full-frame canvas track-free control');
  }
  const native=JSON.parse(readFileSync(join(here,'native-metal.json'))).rows;
  for(const row of rows.filter(r=>r.kind==='canvas')) {
    const reference=native.find(r=>r.mode==='encoded'&&r.dark===row.dark&&r.background===row.background&&r.includeTrack);
    assert.deepEqual(row.pixel,reference.pixel);
  }
  console.log(JSON.stringify({browser:await send('Browser.getVersion'),source,recipe,thumbRecipe,screenshots:scratch,fullFrameCanvasControlMaxDelta:0,rows},null,2));
} finally {
  await Promise.race([closeBrowser().catch(()=>{}),new Promise(r=>setTimeout(r,1000))]);
  ws?.close();chrome.kill();server.close();
}
