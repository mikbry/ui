// Node 22+, no dependencies. JSON stdout; all files served from this checkout.
import { createServer } from 'node:http';
import { readFile, writeFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { execFileSync, spawn } from 'node:child_process';
import { extname } from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { classifyAdapter, requireAppleMetal } from './adapter-evidence.mjs';
import { loadSwiftShaderBaseline } from './canvas-baseline.mjs';
import { checkProductionCanvas } from './check-production-canvas.mjs';
import { checkParityCanvas } from './check-parity-canvas.mjs';

const root = new URL('../../../', import.meta.url);
const files = new Map([
  ['/', new URL('canvas.html', import.meta.url)],
  ['/canvas.mjs', new URL('canvas.mjs', import.meta.url)],
  ['/production', new URL('production-canvas.html', import.meta.url)],
  ['/production-canvas.mjs', new URL('production-canvas.mjs', import.meta.url)],
  ['/ui.wgsl', new URL('crates/wgpu/src/render/ui_triangles.wgsl', root)],
  ...['precision_canvas.js', 'precision_canvas_bg.wasm'].map(p => [`/pkg/${p}`, new URL(`examples/precision-canvas/pkg/${p}`, root)]),
  ['/present.wgsl', new URL('crates/wgpu/src/render/present.wgsl', root)],
  ...['webgpu.html', 'tokens.css', 'pkg-canvas/shadcn_parity.js', 'pkg-canvas/shadcn_parity_bg.wasm',
    ...['Regular', 'Medium', 'Bold'].map(weight => `fonts/lato/Lato-${weight}.ttf`),
  ].map(p => [`/${p}`, new URL(`examples/shadcn-parity/${p}`, root)]),
]);
const mimeTypes = {
  '.css': 'text/css',
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.mjs': 'text/javascript',
  '.ttf': 'font/ttf',
  '.wasm': 'application/wasm',
};
const production = process.argv.includes('--production');
const parity = process.argv.includes('--parity');
assert.ok(!(production && parity), 'select one canvas probe');
const baseline = production || parity ? null : loadSwiftShaderBaseline();
const wasmPath = parity ? '/pkg-canvas/shadcn_parity_bg.wasm' : '/pkg/precision_canvas_bg.wasm';
const wasm = production || parity ? await readFile(files.get(wasmPath)) : null;
const evidence = wasm ? {
  checkoutCommit: execFileSync('git', ['rev-parse', 'HEAD'], {
    cwd: fileURLToPath(root), encoding: 'utf8',
  }).trim(),
  servedWasmSha256: createHash('sha256').update(wasm).digest('hex'),
} : null;
const server = createServer(async (req, res) => {
  try {
    const path = new URL(req.url, 'http://localhost').pathname;
    const file = files.get(path);
    if (!file) { res.writeHead(404).end(); return; }
    res.setHeader('Content-Type', mimeTypes[extname(file.pathname)] ?? 'text/plain');
    res.end(path === wasmPath && wasm ? wasm : await readFile(file));
  } catch { res.writeHead(500).end(); }
});

await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const generated = new URL('target/', root);
await mkdir(generated, { recursive: true });
const profile = await mkdtemp(fileURLToPath(new URL('precision-464-chrome-', generated)));
const chrome = process.env.CHROME_BIN ?? (process.platform === 'darwin' ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const hardwareRequired = process.env.REQUIRE_APPLE_METAL === '1';
const output = new URL(parity ? 'target/precision-464/parity-canvas/'
  : production ? 'target/precision-464/production-canvas/'
  : hardwareRequired ? 'target/precision-464/hardware-canvas/' : 'target/precision-464/canvas/', root);
await mkdir(output, { recursive:true });
await rm(new URL('results.json',output),{force:true});
const extraArgs = (process.env.CHROME_EXTRA_ARGS ?? '').split(/\s+/).filter(Boolean);
let stderr = '', failure, ws, gpu, browser;

let closeBrowser = () => Promise.resolve();
const chromeArgs = ['--headless=new', '--disable-component-update', '--disable-background-networking', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--force-device-scale-factor=1', '--force-color-profile=srgb', '--window-size=800,600', ...extraArgs, 'about:blank'];
const child = spawn(chrome, chromeArgs, { stdio: ['ignore', 'ignore', 'pipe'] });
child.stderr.on('data', data => { stderr = (stderr + data).slice(-4000); });
child.on('error', error => { failure = error; });
child.on('exit', (code, signal) => { failure = new Error(`Chrome exited: ${code ?? signal}\n${stderr}`); });
const deadline = Date.now() + 180000;
let timer;
try {
  if (hardwareRequired && extraArgs.some(a => /swiftshader|software|single-process|in-process-gpu|disable-gpu/i.test(a))) throw Error('Hardware run rejects software/disabled/multiprocess-bypass flags');
  let port;
  while (Date.now() < deadline) {
    if (failure) throw failure;
    try { port = Number((await readFile(`${profile}/DevToolsActivePort`, 'utf8')).split('\n')[0]); } catch {}
    port ||= Number(stderr.match(/DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)/)?.[1]);
    if (port) break;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  if (!port) throw new Error(`Chrome did not start\n${stderr}`);
  browser = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
  gpu = await browserCommand(browser.webSocketDebuggerUrl, 'SystemInfo.getInfo').then(r => r.gpu);
  await writeFile(new URL('browser-gpu.json',output),JSON.stringify({browser,gpu,chrome,chromeArgs},null,2)+'\n');
  const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  ws = new WebSocket(pages.find(p => p.type === 'page').webSocketDebuggerUrl);
  await new Promise((resolve, reject) => { ws.addEventListener('open', resolve, { once: true }); ws.addEventListener('error', reject, { once: true }); });
  let next = 0;
  const pending = new Map();
  ws.addEventListener('message', e => {
    const msg = JSON.parse(e.data), p = pending.get(msg.id);
    if (!p) return;
    pending.delete(msg.id);
    if (msg.error) p.reject(new Error(msg.error.message)); else p.resolve(msg.result);
  });
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++next; pending.set(id, { resolve, reject }); ws.send(JSON.stringify({ id, method, params }));
  });
  closeBrowser = () => send('Browser.close');
  timer = setTimeout(() => { for (const p of pending.values()) p.reject(new Error('CDP study timed out')); ws.close(); }, 180000);
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', {expression, awaitPromise:true, returnByValue:true});
    if(r.exceptionDetails) throw Error(JSON.stringify(r.exceptionDetails));
    return r.result.value;
  };
  if (production || parity) {
    const check = parity ? checkParityCanvas : checkProductionCanvas;
    const rows = await check({
      url: `http://127.0.0.1:${server.address().port}${parity ? '/webgpu.html' : '/production'}`,
      send, evaluate, output,
      verifyAdapter: adapter => (hardwareRequired ? requireAppleMetal : classifyAdapter)(adapter, gpu),
    });
    const result = { ...evidence, hardwareRequired, browser: await send('Browser.getVersion'), gpu, rows };
    await writeFile(new URL('results.json', output), JSON.stringify(result, null, 2) + '\n');
    await rm(new URL('failure.json', output), {force:true});
    console.log(JSON.stringify(result, null, 2));
  } else {
    await runStudy({send, evaluate, gpu});
  }
} catch(error) {
  await writeFile(new URL('failure.json',output),JSON.stringify({status:'failed',error:String(error),stderr,chrome,chromeArgs,browser,gpu},null,2)+'\n');
  throw error;
} finally {
  await Promise.race([closeBrowser().catch(()=>{}), new Promise(resolve=>setTimeout(resolve,1000))]);
  clearTimeout(timer); ws?.close(); child.kill('SIGKILL'); server.closeAllConnections(); server.close();
  // Chrome helpers can inherit stderr and keep Node alive after the report is complete.
  child.stderr.destroy();
  // Only this runner's disposable Chrome profile is removed.
  await rm(profile, { recursive: true, force: true, maxRetries: 3 });
}

async function runStudy({send, evaluate, gpu}) {
  const hash = data => createHash('sha256').update(Buffer.from(data)).digest('hex');
  const at = (data,x,y,w) => data.slice((y*w+x)*4,(y*w+x)*4+4);
  const probes = {surface:[8,8], halo:[72,88], card:[72,72], black10:[24,112], white50:[56,112], gray50:[88,112], witness:[150,20]};
  const rows=[];
  const matrix = [
    ...['dark','light'].flatMap(theme => [['direct',1],['linear8',1],['linear8',4],['srgb',1],['srgb',4],['srgb-view',1],['srgb-view',4]].map(([mode,samples])=>({theme,mode,samples}))),
    {theme:'dark',mode:'missing-encode',samples:1}, {theme:'dark',mode:'double-encode',samples:1},
    ...['linear8','srgb','srgb-view'].flatMap(mode => [1,4].map(samples => ({theme:'dark',mode,samples,transparent:true}))),
    ...[1,4].map(samples => ({theme:'dark',mode:'srgb-view',samples,transparent:true,opaquePresent:true})),
    {theme:'dark',mode:'srgb',samples:4,repeat:true},
  ];
  for(const test of matrix) {
    const {theme,mode,samples,transparent=false,opaquePresent=false}=test;
    const search=`?mode=${mode}&samples=${samples}&theme=${theme}&alpha=${transparent?'transparent':'opaque'}&negative=${opaquePresent?'opaque-present':'none'}`;
    await send('Page.navigate', {url:`http://127.0.0.1:${server.address().port}/${search}`});
    for(let i=0;;i++) {
      if(await evaluate(`location.search === '${search}' && !!window.study`)) break;
      assert.ok(i<600, 'Page did not initialize');
      await new Promise(r=>setTimeout(r,50));
    }
    const adapter=await evaluate('(async()=>{for(let i=0;i<600;i++){if(window.adapterEvidence)return window.adapterEvidence;await new Promise(r=>setTimeout(r,50));}throw Error("Adapter evidence unavailable")})()');
    const adapterClassification=(hardwareRequired?requireAppleMetal:classifyAdapter)(adapter,gpu);
    await writeFile(new URL('adapter.json',output),JSON.stringify({adapter,adapterClassification,gpu},null,2)+'\n');
    const measured=await evaluate('window.study');
    await writeFile(new URL('adapter.json',output),JSON.stringify({adapter:measured.adapter,adapterClassification,gpu},null,2)+'\n');
    measured.adapterClassification=adapterClassification;
    assert.ok(measured.adapter.limits.maxTextureDimension2D>=192,'adapter texture limit captured');
    assert.ok(measured.adapter.deviceCapabilities.limits.maxTextureDimension2D>=192,'device texture limit captured');
    assert.ok(measured.adapter.deviceCapabilities.features.every(f=>measured.adapter.features.includes(f)),'enabled features advertised by adapter');
    assert.equal(measured.width,192); assert.equal(measured.height,128); assert.equal(measured.dpr,1);
    const pipelines=measured.trace.filter(t=>t.op==='createRenderPipeline');
    assert.ok(pipelines.length>=4,'real UI, analytic shadow, image and Slug pipelines');
    assert.ok(pipelines.some(t=>t.actual.entry.includes('shadow')));
    if(mode==='direct') {
      assert.ok(pipelines.some(t=>t.actual.entry.includes('encode_srgb')),'shipped encoded entry point');
      assert.ok(!measured.trace.some(t=>t.op==='present'),'direct canvas has no present pass');
    } else {
      assert.ok(pipelines.every(t=>!t.actual.entry.includes('encode_srgb')),'linear fragment outputs before storage');
      assert.ok(pipelines.every(t=>t.actual.samples===samples),'retarget all production lanes');
      const attachments=measured.trace.filter(t=>t.op==='colorAttachment');
      assert.ok(attachments.length>=2,'clear then production load/composition');
      assert.ok(attachments.every(t=>t.resolve===(samples===4)),'explicit resolve on each persistent MSAA segment');
    }
    const {raw,display,...metadata}=measured;
    const shot=await send('Page.captureScreenshot',{format:'png',clip:{x:0,y:0,width:192,height:128,scale:1}});
    const screenshot=await evaluate(`(async()=>{const i=new Image();i.src='data:image/png;base64,${shot.data}';await i.decode();const c=document.createElement('canvas');c.width=192;c.height=128;const x=c.getContext('2d');x.drawImage(i,0,0);return [...x.getImageData(0,0,192,128).data]})()`);
    // Opaque canvas presentation forces compositor alpha to 255. Its raw
    // attachment alpha can differ; retain it separately, compare RGB bytes.
    const composited=display.map((v,i)=>i%4===3?255:transparent?Math.min(255,v+255-display[i-i%4+3]):v);
    const maxScreenshotDelta=Math.max(...composited.map((v,i)=>Math.abs(v-screenshot[i])));
    const name=`${theme}-${mode}-${samples}${transparent?'-transparent':''}${opaquePresent?'-opaque-present-negative':''}${test.repeat?'-repeat':''}`;
    await writeFile(new URL(`${name}.png`,output),Buffer.from(shot.data,'base64'));
    await writeFile(new URL(`${name}-raw.rgba`,output),Buffer.from(raw));
    await writeFile(new URL(`${name}-display.rgba`,output),Buffer.from(display));
    if(maxScreenshotDelta>1) {
      const differences=[];
      for(let i=0;i<display.length;i+=4) if(display.slice(i,i+4).some((v,j)=>Math.abs(v-screenshot[i+j])>1)) differences.push({x:i/4%192,y:Math.floor(i/4/192),gpu:display.slice(i,i+4),shot:screenshot.slice(i,i+4)});
      await writeFile(new URL(`${name}-mismatch.json`,output),JSON.stringify({metadata,rect:await evaluate('JSON.stringify(document.querySelector("#gpu").getBoundingClientRect())'),differences},null,2));
    }
    assert.ok(maxScreenshotDelta<=1, `${name}: Canvas/compositor mismatch: ${maxScreenshotDelta}`);
    assert.ok(screenshot.every((v,i)=>i%4!==3||v===255),`${name}: opaque compositor output`);
    if(mode!=='direct'&&!transparent) assert.ok(display.every((v,i)=>i%4!==3||v===255),`${name}: experimental opaque storage`);
    const probe = data => Object.fromEntries(Object.entries(probes).map(([k,[x,y]])=>[k,at(data,x,y,192)]));
    rows.push({...metadata, repeat:!!test.repeat, rawProbes:probe(raw),displayProbes:probe(display),screenshotProbes:probe(screenshot),haloProfile:[86,87,88,89,90].map(y=>({y,raw:at(raw,72,y,192),display:at(display,72,y,192)})),rawSha256:hash(raw),displaySha256:hash(display),screenshotSha256:hash(Buffer.from(shot.data,'base64')),maxScreenshotDelta,artifact:name,display});
  }
  const find=(dark,mode,samples=1)=>rows.find(r=>r.dark===dark&&r.mode===mode&&r.samples===samples&&!r.repeat&&!r.transparent);
  const diff=(a,b)=>{let max=0,changed=0,sum=0;for(let i=0;i<a.length;i++){const d=Math.abs(a[i]-b[i]);max=Math.max(max,d);changed+=d!==0;sum+=d;}return {max,changedChannels:changed,mean:sum/a.length};};
  const comparisons=[];
  for(const dark of [true,false]) {
    for(const samples of [1,4]) {
      const linear=find(dark,'linear8',samples),srgb=find(dark,'srgb',samples),view=find(dark,'srgb-view',samples);
      assert.ok(diff(srgb.display,view.display).max<=1,'single encoding: plain/sRGB present views must agree');
      if(dark) {
        assert.equal(linear.rawProbes.surface[0],1);
        assert.equal(linear.rawProbes.black10[0],linear.rawProbes.surface[0]);
        assert.equal(linear.displayProbes.surface[0],linear.displayProbes.black10[0]);
        assert.ok(srgb.displayProbes.black10[0]<srgb.displayProbes.surface[0]);
        assert.ok(srgb.displayProbes.surface[0]<srgb.displayProbes.halo[0]&&srgb.displayProbes.halo[0]<srgb.displayProbes.card[0]);
        assert.equal(srgb.rawProbes.surface[0],srgb.displayProbes.surface[0]);
      }
      assert.ok(Math.abs(srgb.displayProbes.gray50[0]-128)<=1,'authored gray survives one encoding');
      comparisons.push({dark,samples,candidateVsLinear:diff(srgb.display,linear.display),presentViews:diff(srgb.display,view.display)});
    }
    const one=find(dark,'srgb'),four=find(dark,'srgb',4);
    // Compare the geometric witness region, excluding the analytic card.
    let changed=0;
    for(let y=0;y<64;y++)for(let x=136;x<192;x++)if(at(one.display,x,y,192).some((v,i)=>v!==at(four.display,x,y,192)[i]))changed++;
    assert.ok(changed>0,'4x must alter the diagonal witness coverage');
    comparisons.push({dark,msaaWitnessChangedPixels:changed});
  }
  const direct=find(true,'direct'),correct=find(true,'srgb'),missing=find(true,'missing-encode'),double=find(true,'double-encode');
  assert.ok(correct.displayProbes.white50[0]>direct.displayProbes.white50[0]+40,'linear and encoded blending must separate');
  assert.ok(missing.displayProbes.gray50[0]<70,'missing OETF negative control');
  assert.ok(double.displayProbes.gray50[0]>175,'double OETF negative control');
  assert.equal(rows.at(-1).displaySha256,find(true,'srgb',4).displaySha256,'repeat page draw');
  const transparentFind=(mode,samples,opaquePresent=false)=>rows.find(r=>r.transparent&&r.mode===mode&&r.samples===samples&&r.opaquePresent===opaquePresent);
  for(const samples of [1,4]) {
    const plain=transparentFind('srgb',samples),view=transparentFind('srgb-view',samples),bad=transparentFind('srgb-view',samples,true);
    assert.ok(diff(plain.display,view.display).max<=1,'transparent present views agree after unpremultiply/encode/premultiply');
    for(const mode of ['linear8','srgb','srgb-view']) {
      const row=transparentFind(mode,samples);
      assert.deepEqual(row.displayProbes.surface,[0,0,0,0],'transparent clear remains zero');
      assert.ok(Math.abs(row.rawProbes.white50[3]-128)<=1,'fractional source alpha');
      assert.ok(Math.abs(row.displayProbes.white50[0]-row.displayProbes.white50[3])<=1,'white is encoded then premultiplied');
      assert.ok(Math.abs(row.displayProbes.witness[0]-32)<=2,'quarter-gray half-alpha witness');
    }
    assert.ok(bad.displayProbes.white50[0]>bad.displayProbes.white50[3]+40,'opaque-present negative exposes unpremultiplied encoding');
    assert.ok(bad.displayProbes.witness[0]>view.displayProbes.witness[0]+8,'negative alters partial-alpha gray');
    comparisons.push({transparent:true,samples,presentViews:diff(plain.display,view.display),opaquePresentNegative:diff(bad.display,view.display)});
  }
  const priorSwiftShader=rows.filter(r=>!r.transparent).map(r=>{
    const prior=baseline.rows.find(b=>b.dark===r.dark&&b.mode===r.mode&&b.samples===r.samples&&b.repeat===r.repeat);
    assert.ok(prior,'existing #764 baseline case');
    return {artifact:r.artifact,priorAdapter:prior.adapter,rawProbes:diff(Object.keys(prior.rawProbes).flatMap(k=>r.rawProbes[k]),Object.values(prior.rawProbes).flat()),displayProbes:diff(Object.keys(prior.displayProbes).flatMap(k=>r.displayProbes[k]),Object.values(prior.displayProbes).flat()),rawHashEqual:r.rawSha256===prior.rawSha256,displayHashEqual:r.displaySha256===prior.displaySha256};
  });
  const sources={ [baseline.ref]:baseline.sha256 };
  for(const path of ['docs/studies/precision-464/adapter-evidence.mjs','docs/studies/precision-464/canvas-baseline.mjs','docs/studies/precision-464/canvas.mjs','docs/studies/precision-464/run-canvas.mjs','examples/precision-canvas/src/lib.rs','crates/web/src/canvas.rs','crates/wgpu/src/render/present.wgsl','examples/precision-canvas/pkg/precision_canvas_bg.wasm']) sources[path]=hash(await readFile(new URL(path,root)));
  const result={hardwareRequired,gpu,chrome,chromeArgs,priorSwiftShader,browser:await send('Browser.getVersion'),chromeExtraArgs:process.env.CHROME_EXTRA_ARGS??'',sources,comparisons,rows:rows.map(({display,...r})=>r)};
  await writeFile(new URL('results.json',output),JSON.stringify(result,null,2)+'\n');
  await rm(new URL('failure.json',output),{force:true});
  console.log(JSON.stringify(result,null,2));
}

// SystemInfo is available only on the browser CDP target.
async function browserCommand(url, method) {
  const socket=new WebSocket(url);
  try {
    return await new Promise((resolve,reject)=>{
      const timeout=setTimeout(()=>reject(Error(`${method} timed out`)),10000);
      const finish=(fn,value)=>{clearTimeout(timeout);fn(value);};
      socket.addEventListener('open',()=>socket.send(JSON.stringify({id:1,method})),{once:true});
      socket.addEventListener('error',()=>finish(reject,Error(`${method} connection failed`)),{once:true});
      socket.addEventListener('message',e=>{const r=JSON.parse(e.data);if(r.id===1)finish(r.error?reject:resolve,r.error?Error(r.error.message):r.result);});
    });
  } finally { socket.close(); }
}
