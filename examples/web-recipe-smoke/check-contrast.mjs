// #204 selectable DOM palette proof. Node 22+, Chrome, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target/contrast-probe');
await mkdir(target, { recursive: true });
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
await readFile(resolve(root, 'target/contrast-pkg/web_recipe_smoke_bg.wasm'));
const html = await readFile(new URL('./contrast.html', import.meta.url), 'utf8');
const css = await readFile(resolve(root, 'crates/web/styles.css'), 'utf8');
const palette = await readFile(resolve(root, 'crates/web/high-contrast.css'), 'utf8');
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://localhost');
    if (url.pathname === '/contrast.html') {
      response.setHeader('Content-Type', 'text/html');
      response.end(url.searchParams.has('regressed') ? html.replace('/high-contrast.css', '/high-contrast.css?regressed') : html);
    } else if (url.pathname === '/styles.css') {
      response.setHeader('Content-Type', 'text/css');
      response.end(css);
    } else if (url.pathname === '/high-contrast.css') {
      response.setHeader('Content-Type', 'text/css');
      response.end(url.searchParams.has('regressed') ? '' : palette);
    } else if (['/pkg/web_recipe_smoke.js', '/pkg/web_recipe_smoke_bg.wasm'].includes(url.pathname)) {
      response.setHeader('Content-Type', url.pathname.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
      response.end(await readFile(resolve(root, 'target/contrast-pkg', url.pathname.split('/').pop())));
    } else response.writeHead(404).end();
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

async function run(regressed = false) {
  const dir = await mkdtemp(resolve(target, 'chrome-'));
  let stderr = '', ws, child;
  const pending = new Map();
  let nextId = 0;
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++nextId;
    const timer = setTimeout(() => { pending.delete(id); reject(Error(`${method} timed out`)); }, 10000);
    pending.set(id, { resolve, reject, timer });
    ws.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async expression => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    assert(!exceptionDetails, JSON.stringify(exceptionDetails));
    return result.value;
  };
  try {
    child = spawn(chrome, ['--headless=new', '--no-first-run', '--no-default-browser-check',
      '--window-size=1280,1050', '--disable-gpu', ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean), '--remote-debugging-port=0', `--user-data-dir=${dir}`, 'about:blank']);
    child.stderr.on('data', data => { stderr += data; });
    let launchError;
    child.on('error', error => { launchError = error; });
    let port;
    const deadline = Date.now() + 15000;
    while (!port && Date.now() < deadline) {
      if (launchError) throw launchError;
      assert(child.exitCode === null && child.signalCode === null, `Chrome exited: ${stderr}`);
      try { port = Number((await readFile(resolve(dir, 'DevToolsActivePort'), 'utf8')).split('\n')[0]); }
      catch (error) { if (error.code !== 'ENOENT') throw error; }
      if (!port) await delay(50);
    }
    assert(port, `Chrome startup timed out: ${stderr}`);
    const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(10000) })).json();
    ws = new WebSocket(pages.find(page => page.type === 'page').webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error('CDP connection timed out')), 10000);
      ws.addEventListener('open', () => { clearTimeout(timer); resolve(); }, { once: true });
      ws.addEventListener('error', () => { clearTimeout(timer); reject(Error('CDP connection failed')); }, { once: true });
    });
    ws.addEventListener('message', event => {
      const message = JSON.parse(event.data), call = pending.get(message.id);
      if (!call) return;
      pending.delete(message.id); clearTimeout(call.timer);
      if (message.error) call.reject(Error(JSON.stringify(message.error))); else call.resolve(message.result);
    });
    const browser = (await send('Browser.getVersion')).product;
    await send('Page.navigate', { url: `${origin}/contrast.html${regressed ? '?regressed' : ''}` });
    let ready;
    const mountDeadline = Date.now() + 30000;
    while (Date.now() < mountDeadline) {
      ready = await evaluate('document.documentElement.dataset.smoke');
      if (ready) break;
      await delay(100);
    }
    assert.equal(ready, 'ready', await evaluate('document.body.innerText'));
    const evidence = [];
    const capture = async () => {
      const clip=await evaluate(`({x:0,y:0,width:innerWidth,height:Math.min(innerHeight,Math.ceil(document.body.getBoundingClientRect().bottom+20)),scale:1})`);
      return send('Page.captureScreenshot',{format:'png',clip});
    };
    const key = async (key, code, windowsVirtualKeyCode, modifiers = 0) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode, modifiers });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode, modifiers });
    };
    const rect = selector => evaluate(`(() => {
      const el = document.querySelector(${JSON.stringify(selector)});
      el.scrollIntoView({block:'center', behavior:'instant'});
      const r = el.getBoundingClientRect();
      return {x:r.x,y:r.y,width:r.width,height:r.height};
    })()`);
    const mouse = async (type, selector) => {
      const r = await rect(selector);
      await send('Input.dispatchMouseEvent', { type, x:r.x+r.width/2, y:r.y+r.height/2,
        ...(type === 'mouseMoved' ? {} : { button:'left', clickCount:1 }) });
    };
    const click = async selector => {
      await mouse('mouseMoved', selector);
      await mouse('mousePressed', selector);
      await mouse('mouseReleased', selector);
      await delay(200);
    };
    const sample = async label => {
      await delay(180); // Existing recipe color transitions must settle.
      const state = await evaluate(`(() => {
        const selectors = ['.card','.muted','.contrast-switch','.save','.unavailable','#normal-field',
          '#invalid-field','#disabled-field','.choices button:first-child','.choices button:last-child',
          '.disabled-choices button:last-child'];
        const styles = Object.fromEntries(selectors.map(selector => {
          const el = document.querySelector(selector), s = getComputedStyle(el), r = el.getBoundingClientRect();
          let fill = s.backgroundColor, ancestor = el;
          while ((fill === 'transparent' || fill === 'rgba(0, 0, 0, 0)') && ancestor.parentElement) {
            ancestor = ancestor.parentElement; fill = getComputedStyle(ancestor).backgroundColor;
          }
          return [selector, {color:s.color,background:s.backgroundColor,fill,border:s.borderTopColor,
            borderStyle:s.borderTopStyle,opacity:s.opacity,outline:s.outlineColor,
            outlineWidth:s.outlineWidth,outlineOffset:s.outlineOffset,outlineStyle:s.outlineStyle,
            focus:el === document.activeElement,focusVisible:el.matches(':focus-visible'),
            disabled:el.disabled ?? false,checked:el.getAttribute('aria-checked'),
            invalid:el.getAttribute('aria-invalid'),font:s.fontFamily,
            rect:{x:r.x,y:r.y,width:r.width,height:r.height}}];
        }));
        const s = getComputedStyle(document.querySelector('#normal-field'),'::selection');
        const placeholder=getComputedStyle(document.querySelector('#placeholder-field'),'::placeholder');
        return {high:document.body.classList.contains('mikui-high-contrast'),
          dark:document.body.classList.contains('dark'),zoom:getComputedStyle(document.body).zoom,
          storage:localStorage.getItem('mikui-contrast-mode'),styles,
          selection:{color:s.color,fill:s.backgroundColor},
          placeholder:{color:placeholder.color,opacity:placeholder.opacity},
          pressed:document.querySelector('.contrast-switch').getAttribute('aria-pressed'),
          scheme:getComputedStyle(document.documentElement).colorScheme,
          viewport:{width:innerWidth,height:innerHeight,dpr:devicePixelRatio}};
      })()`);
      state.label = label;
      evidence.push(state);
      return state;
    };
    const rgb = value => {
      const values = value.match(/[\d.]+/g)?.map(Number);
      assert(values?.length === 3, `opaque RGB value required: ${value}`);
      return values;
    };
    const luminance = color => rgb(color).map(c => {
      c /= 255; return c <= .04045 ? c / 12.92 : ((c+.055)/1.055)**2.4;
    }).reduce((sum,c,i) => sum+c*[.2126,.7152,.0722][i],0);
    const ratio = (a,b) => {
      const x=luminance(a), y=luminance(b); return (Math.max(x,y)+.05)/(Math.min(x,y)+.05);
    };
    const checkHigh = state => {
      assert.equal(state.high,true);
      assert.equal(state.pressed,'true');
      assert.equal(state.scheme,'dark');
      assert.equal(state.styles['.card'].fill,'rgb(0, 0, 0)', 'selected palette paints the Card');
      state.ratios = {};
      for (const [selector,s] of Object.entries(state.styles)) {
        const text = ratio(s.color,s.fill);
        assert(text >= 7, `${selector} text contrast ${text} >=7`);
        assert.equal(s.opacity,'1', `${selector} remains opaque`);
        state.ratios[selector] = {text};
        if (s.borderStyle !== 'none') {
          const border = ratio(s.border,'rgb(0, 0, 0)');
          assert(border >=3, `${selector} boundary ${border} >=3`);
          state.ratios[selector].border = border;
        }
        if (s.focusVisible) {
          assert.equal(s.outlineStyle,'solid');
          assert.equal(s.outlineWidth,'2px');
          assert(ratio(s.outline,'rgb(0, 0, 0)') >=3, 'focus against adjacent black');
        }
      }
      assert(ratio(state.selection.color,state.selection.fill)>=7);
      assert(ratio(state.placeholder.color,state.styles['#normal-field'].fill)>=7);
      assert.equal(state.placeholder.opacity,'1');
    };
    // Decode the actual screenshot in Chrome to verify opaque paint and outlines,
    // not just token literals. Text ratios above describe authored full-coverage
    // foregrounds; antialiased glyph-edge pixels are not the contrast metric.
    const screenshot = async (name,state) => {
      const shot = await capture();
      await writeFile(resolve(target,`${name}.png`),Buffer.from(shot.data,'base64'));
      const points = [
        {name:'card',x:state.styles['.card'].rect.x+10,y:state.styles['.card'].rect.y+10,expected:[0,0,0]},
      ];
      {const s=state.styles['.save'],r=s.rect,z=Number(state.zoom);
        points.push({name:'button fill',x:r.x+10*z,y:r.y+5*z,expected:rgb(s.fill)});}
      for (const selector of ['#normal-field','#invalid-field','#disabled-field']) {
        const s=state.styles[selector], r=s.rect, z=Number(state.zoom);
        points.push({name:selector,x:r.x+r.width/2,y:r.y+5*z,expected:rgb(s.fill)});
        if(s.focusVisible) points.push({name:selector+' outline',x:r.x-3*z,y:r.y+r.height/2,expected:[255,255,0]});
      }
      const paint = await evaluate(`(async () => {
        const im=new Image(); im.src='data:image/png;base64,${shot.data}'; await im.decode();
        const c=document.createElement('canvas'); c.width=im.width;c.height=im.height;
        const ctx=c.getContext('2d');ctx.drawImage(im,0,0);
        const points=${JSON.stringify(points)}.map(p=>({...p,actual:[...ctx.getImageData(Math.round(p.x),Math.round(p.y),1,1).data].slice(0,3)}));
        const r=${JSON.stringify(state.styles['#invalid-field'].rect)},z=${Number(state.zoom)};
        const pixels=ctx.getImageData(Math.ceil(r.x+8*z),Math.ceil(r.y+8*z),Math.floor(r.width-16*z),Math.floor(r.height-16*z)).data;
        let yellow=0;
        for(let i=0;i<pixels.length;i+=4) if(pixels[i]===255 && pixels[i+1]===255 && pixels[i+2]===0)yellow++;
        return {points,yellow};
      })()`);
      state.pixels=paint.points;
      if(state.styles['#invalid-field'].focusVisible) {
        state.selectionPixelCount=paint.yellow;
        assert(paint.yellow>0,'selected input text has a painted yellow highlight');
      }
      for(const pixel of state.pixels) assert.deepEqual(pixel.actual,pixel.expected,`painted ${pixel.name}`);
    };
    if(regressed) {
      await click('.contrast-switch');
      const state=await sample('missing-palette-negative-control');
      assert.equal(state.high,true,'class still selected in negative control');
      assert.throws(()=>checkHigh(state),{code:'ERR_ASSERTION'},'class alone must fail painted palette assertion');
      return {browser,negativeControl:'selected class without palette CSS rejected',evidence};
    }
    for (const dark of [false,true]) {
      for (const zoom of [1,1.5,2]) {
        const name=`${dark?'dark':'light'}-${zoom}`;
        await evaluate(`window.contrastTheme(${dark}); document.body.style.zoom='${zoom}'`);
        await mouse('mouseMoved','.title');
        const before=await sample(name+'-standard');
        assert.equal(before.high,false);
        if(zoom===1) {
          const shot=await capture();
          await writeFile(resolve(target,`${name}-standard.png`),Buffer.from(shot.data,'base64'));
        }
        await click('.contrast-switch');
        await mouse('mouseMoved','.title');
        const high=await sample(name+'-high'); checkHigh(high);
        assert.equal(high.dark,dark,'mode preserved');
        assert.equal(high.storage,'high');
        for(const selector of Object.keys(before.styles)) {
          // Border style switches to dashed for disabled controls, width stays 1px.
          assert.deepEqual(high.styles[selector].rect,before.styles[selector].rect,'toggle preserves geometry');
          assert.equal(high.styles[selector].font,before.styles[selector].font,'font policy unchanged');
        }
        await mouse('mouseMoved','.save');
        const hover=await sample(name+'-hover'); checkHigh(hover);
        if(zoom===1) await screenshot(name+'-hover',hover);
        await mouse('mousePressed','.save');
        const pressed=await sample(name+'-pressed'); checkHigh(pressed);
        if(zoom===1) await screenshot(name+'-pressed',pressed);
        await mouse('mouseReleased','.save');
        await click('.unavailable');
        assert.equal(await evaluate('document.querySelector("#events").textContent.includes("disabled;")'),false);
        // Tab from the setting to Save, then past the disabled button to inputs.
        await click('.contrast-switch'); // standard
        await key(' ','Space',32); // trusted keyboard restores high contrast
        await key('Tab','Tab',9);
        const focus=await sample(name+'-keyboard-button'); checkHigh(focus);
        assert(focus.styles['.save'].focusVisible);
        await key('Tab','Tab',9);
        assert.equal(await evaluate('document.activeElement.id'),'normal-field');
        await key('Tab','Tab',9);
        assert.equal(await evaluate('document.activeElement.id'),'placeholder-field');
        await key('Tab','Tab',9);
        const invalid=await sample(name+'-keyboard-invalid'); checkHigh(invalid);
        assert(invalid.styles['#invalid-field'].focusVisible);
        assert(await evaluate(`(() => {const e=document.querySelector('#invalid-field');return e.selectionEnd>e.selectionStart;})()`),'Tab selects field text');
        await screenshot(name+'-high',invalid);
        await click('.choices button:last-child');
        const selected=await sample(name+'-selected'); checkHigh(selected);
        assert.equal(selected.styles['.choices button:last-child'].checked,'true');
        if(zoom===1) await screenshot(name+'-selected',selected);
        await click('.choices button:first-child'); // restore selection before comparing standard state
        await click('.contrast-switch');
        await mouse('mouseMoved','.title');
        const restored=await sample(name+'-restored');
        for(const selector of Object.keys(before.styles)) {
          for(const prop of ['color','background','fill','border','opacity','font'])
            assert.equal(restored.styles[selector][prop],before.styles[selector][prop],`restored ${selector} ${prop}`);
        }
      }
    }
    // The Rust setting, not a manually applied CSS class, survives a real reload.
    await evaluate("document.body.style.zoom='1'");
    await click('.contrast-switch');
    await evaluate("document.documentElement.dataset.smoke='reloading'");
    await send('Page.reload');
    for(let i=0;i<100;i++) {
      if(await evaluate('document.documentElement.dataset.smoke')==='ready') break;
      await delay(100);
    }
    const reloaded=await sample('reloaded'); checkHigh(reloaded);
    const ax=(await send('Accessibility.getFullAXTree')).nodes;
    const accessibility=ax.filter(n=>['textbox','button','radio'].includes(n.role?.value)).map(n=>({
      role:n.role.value,name:n.name?.value,properties:n.properties.filter(p=>['disabled','invalid','checked'].includes(p.name))
        .map(p=>({name:p.name,value:p.value.value}))}));
    assert(accessibility.some(n=>n.name==='Invalid value' && n.properties.some(p=>p.name==='invalid'&&p.value==='true')));
    await send('Emulation.setEmulatedMedia',{features:[{name:'forced-colors',value:'active'}]});
    await sample('high-with-forced-colors');
    assert.equal(await evaluate("matchMedia('(forced-colors: active)').matches"),true);
    assert.equal(await evaluate("getComputedStyle(document.body).forcedColorAdjust"),'auto');
    assert.equal(await evaluate("getComputedStyle(document.querySelector('.choices button:first-child')).textDecorationLine"),'underline');
    return {browser,scales:'host CSS zoom; native #179 tested separately',evidence,accessibility,forcedColorsCoexistence:true};
  } catch(error) {
    console.error(error); throw error;
  } finally {
    if(ws?.readyState === WebSocket.OPEN) await send('Browser.close').catch(()=>{});
    ws?.close();
    for(const call of pending.values()) {clearTimeout(call.timer);call.reject(Error('browser closed'));}
    if(child && child.exitCode===null && child.signalCode===null) {
      const exited = new Promise(resolve=>child.once('exit',resolve));
      child.kill();
      await Promise.race([exited,delay(1500)]);
      if(child.exitCode===null && child.signalCode===null) {child.kill('SIGKILL'); await exited;}
    }
    await rm(dir,{recursive:true,force:true});
  }
}
try {
  const results=[await run(),await run(true)];
  await writeFile(resolve(target,'measurements.json'),JSON.stringify(results,null,2)+'\n');
  console.log(`PASS: selectable palette, text/boundary contrast, painted pixels, pointer/keyboard states, zoom, persistence, restoration, forced colors and negative control (${results[0].browser})`);
} finally {server.close();}
