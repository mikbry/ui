// Node 22+. Requires CHROME_BIN, TAILWIND_CLI (locked 4.1.12), and ./pkg/.
// Every measured byte comes from a real Chromium screenshot, including WebGPU.
import { mkdtempSync, readFileSync, writeFileSync, cpSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import assert from 'node:assert/strict';

const here = dirname(fileURLToPath(import.meta.url));
const scratch = mkdtempSync(join(tmpdir(), 'destructive-audit-'));
const cli = process.env.TAILWIND_CLI;
assert.equal(JSON.parse(readFileSync(join(dirname(cli), '../package.json'))).version, '4.1.12');
// Exact destructive variant from public shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4
// apps/v4/registry/new-york-v4/ui/button.tsx (verified independently of #724).
const recipe = 'bg-destructive text-white hover:bg-destructive/90 focus-visible:ring-destructive/20 dark:bg-destructive/60 dark:focus-visible:ring-destructive/40';
cpSync(join(here, '../shadcn-parity/tokens.css'), join(scratch, 'tokens.css'));
cpSync(join(here, 'pkg'), join(scratch, 'pkg'), {recursive:true});
const css = readFileSync(join(here, '../shadcn-parity/shadcn-source.css'), 'utf8')
  .replace('@import "tailwindcss";', `@import "${join(dirname(cli), '../../../tailwindcss/index.css')}";`)
  .replace('@source "./shadcn.html";', '@source "./index.html";');
writeFileSync(join(scratch, 'input.css'), css);
writeFileSync(join(scratch, 'index.html'), `<!doctype html><link rel="stylesheet" href="tokens.css"><link rel="stylesheet" href="output.css">
<style>body{margin:0}button{position:absolute;left:8px;top:8px;width:64px;height:36px;border:0;border-radius:0;box-shadow:none;transition:none;outline:none}canvas{position:absolute;left:0;top:0;width:128px;height:64px}</style>
<button id="reference" class="${recipe}"></button><canvas id="gpu" hidden></canvas>
<script type="module">import init, {paint} from './pkg/destructive_token_audit.js'; await init(); window.paint=paint;</script>`);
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
  '--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4',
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
  assert.equal(await evaluate("matchMedia('(hover: hover)').matches"),true);
  const rows=[];
  for(const [dark,background] of [[false,255],[false,245],[true,10],[true,23]]) {
    for(let state=0;state<=2;state++) {
      await evaluate(`document.documentElement.className=${JSON.stringify(dark?'dark':'')};document.body.style.background='rgb(${background},${background},${background})';gpu.hidden=true;reference.hidden=false;`);
      await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:state===0?200:32,y:32});
      if(state===2)await send('Input.dispatchMouseEvent',{type:'mousePressed',x:32,y:32,button:'left',clickCount:1});
      const computed=await evaluate(`({fill:getComputedStyle(reference).backgroundColor,hover:reference.matches(':hover'),active:reference.matches(':active')})`);
      assert.equal(computed.hover,state!==0);assert.equal(computed.active,state===2);
      for(const kind of ['dom','baseline','candidate']) {
        let adapter;
        if(kind!=='dom') {
          adapter=await evaluate(`reference.hidden=true;gpu.hidden=false;window.paint(gpu,${dark},${background},${state},${kind==='candidate'})`);
          // Wait for submission and presentation; screenshots are the evidence.
          await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
        }
        const {data}=await send('Page.captureScreenshot',{format:'png',clip:{x:0,y:0,width:128,height:64,scale:1}});
        const pixels=await evaluate(`(async()=>{const i=new Image();i.src='data:image/png;base64,${data}';await i.decode();const c=document.createElement('canvas');c.width=128;c.height=64;const x=c.getContext('2d');x.drawImage(i,0,0);return {pixel:[...x.getImageData(32,32,1,1).data],backdropPixel:[...x.getImageData(0,0,1,1).data]}})()`);
        assert.deepEqual(pixels.backdropPixel,[background,background,background,255]);
        assert.equal(pixels.pixel[3],255);
        writeFileSync(join(scratch,`${dark?'dark':'light'}-${background}-${state}-${kind}.png`),Buffer.from(data,'base64'));
        rows.push({dark,background,state,kind,...pixels,...(kind==='dom'?{computed}:{adapter})});
      }
      if(state===2)await send('Input.dispatchMouseEvent',{type:'mouseReleased',x:32,y:32,button:'left',clickCount:1});
    }
  }
  // Idle CSS and hover/held are independently pinned; baseline is allowed its
  // documented mismatch. Candidate encoded output must match within one byte.
  for(const row of rows.filter(r=>r.kind==='dom')) {
    const expected = row.dark ? (row.background===10?[158,64,66]:[163,69,71]) : row.state===0 ? [231,0,11] : row.background===255?[234,26,35]:[233,25,34];
    assert.deepEqual(row.pixel,[...expected,255],JSON.stringify(row));
    const candidate=rows.find(r=>r.kind==='candidate'&&r.dark===row.dark&&r.background===row.background&&r.state===row.state);
    assert.ok(candidate.pixel.slice(0,3).every((v,i)=>Math.abs(v-expected[i])<=1),JSON.stringify(candidate));
  }
  const native=JSON.parse(readFileSync(join(here,'native-metal.json'))).rows;
  for(const row of rows.filter(r=>r.kind!=='dom')) {
    const reference=native.find(r=>r.mode==='encoded'&&r.dark===row.dark&&r.background===row.background&&r.state===row.state&&r.candidate===(row.kind==='candidate'));
    assert.ok(row.pixel.every((v,i)=>Math.abs(v-reference.pixel[i])<=1),JSON.stringify(row));
  }
  for(const row of rows.filter(r=>r.state===1)) {
    const held=rows.find(r=>r.state===2&&r.kind===row.kind&&r.dark===row.dark&&r.background===row.background);
    assert.deepEqual(row.pixel,held.pixel);
  }
  console.log(JSON.stringify({browser:await send('Browser.getVersion'),recipe,screenshots:scratch,rows},null,2));
} finally {
  await Promise.race([closeBrowser().catch(()=>{}),new Promise(r=>setTimeout(r,1000))]);
  ws?.close();chrome.kill();server.close();
}
