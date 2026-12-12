// Bounded #276 DOM measurement. Called by check.mjs --parity; no shared harness.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
const { PNG } = createRequire(new URL('./reference/package.json', import.meta.url))('pngjs');

export async function measureSheet({ send, evaluate, browser, browserErrors, origin, root }) {
  const out = resolve(root, 'target/sheet-parity');
  await mkdir(out, {recursive:true});
  const cases = [];
  await writeFile(resolve(out,'report.json'),JSON.stringify({browser,checks:'RUNNING',cases},null,2)+'\n');
  const waitFor = async (expression, label) => {
    const deadline = Date.now() + 15000;
    while (!await evaluate(expression) && Date.now() < deadline) await delay(50);
    assert(await evaluate(expression), label);
  };
  const key = async (key, shift = false) => {
    const windowsVirtualKeyCode = {Tab:9, Escape:27, Enter:13, ' ':32}[key];
    for (const type of ['keyDown','keyUp']) await send('Input.dispatchKeyEvent', {
      type, key, code:key===' '?'Space':key, modifiers:shift ? 8 : 0, windowsVirtualKeyCode,
      ...(key === 'Enter' && type === 'keyDown' ? {text:'\r'} : {}),
      ...(key === ' ' && type === 'keyDown' ? {text:' '} : {}),
    });
  };
  const active = () => evaluate(`(() => {
    const e=document.activeElement;
    return e.matches('input') ? 'Name' : e.textContent.trim();
  })()`);
  const click = async selector => {
    const p = await evaluate(`(() => {const e=document.querySelector(${JSON.stringify(selector)});
      const r=e.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};})()`);
    for (const type of ['mousePressed','mouseReleased']) await send('Input.dispatchMouseEvent', {type,...p,button:'left',clickCount:1});
  };
  const snapshot = (panel, close, reference) => evaluate(`(() => {
    const p=document.querySelector(${JSON.stringify(panel)}), c=document.querySelector(${JSON.stringify(close)});
    const rect=e=>{const r=e.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height};};
    const style=e=>{const s=getComputedStyle(e); return Object.fromEntries([
      'backgroundColor','color','borderTopWidth','borderRightWidth','borderBottomWidth','borderLeftWidth',
      'borderLeftColor','borderRightColor','paddingTop','paddingRight','paddingBottom','paddingLeft',
      'boxShadow','overflowX','overflowY','outlineWidth','outlineStyle','outlineColor','outlineOffset',
      'opacity','fontSize','fontFamily','fontWeight','lineHeight'].map(k=>[k,s[k]]));};
    const scrim=${reference ? "getComputedStyle(document.querySelector('[data-slot=sheet-overlay]'))" : "getComputedStyle(p,'::backdrop')"};
    return {panel:{rect:rect(p),style:style(p),clientWidth:p.clientWidth,clientHeight:p.clientHeight,
      scrollWidth:p.scrollWidth,scrollHeight:p.scrollHeight,scrollTop:p.scrollTop},
      close:{rect:rect(c),style:style(c),active:c===document.activeElement,focusVisible:c.matches(':focus-visible')},
      title:{rect:rect(p.querySelector('h2')),style:style(p.querySelector('h2'))},
      scrim:scrim.backgroundColor,active:document.activeElement.id || document.activeElement.textContent.trim(),
      viewport:{width:innerWidth,height:innerHeight,layoutWidth:document.documentElement.clientWidth,layoutHeight:document.documentElement.clientHeight},
      documentScroll:{x:scrollX,y:scrollY},labels:{title:p.querySelector('h2').textContent,
        name:p.querySelector('label').textContent.trim(),value:p.querySelector('input').value,
        action:p.querySelector('input').closest('div').querySelector('button').textContent,
        disabled:p.querySelector('button:disabled').textContent,scroll:p.querySelector('p').textContent,close:c.textContent.trim()}};
  })()`);
  const capture = async (name, snapshot) => {
    const {data} = await send('Page.captureScreenshot', {format:'png',captureBeyondViewport:false});
    const bytes=Buffer.from(data,'base64'), png=PNG.sync.read(bytes);
    await writeFile(resolve(out,name+'.png'),bytes);
    const r=snapshot.panel.rect, side=name.includes('-left-')?'left':'right';
    const sample=(x,y)=>{
      x=Math.max(0,Math.min(png.width-1,Math.floor(x)));
      y=Math.max(0,Math.min(png.height-1,Math.floor(y)));
      return [...png.data.subarray((y*png.width+x)*4,(y*png.width+x)*4+4)];
    };
    const c=snapshot.close.rect;
    const points={panel:[r.x+r.width/2,png.height-40],
      scrim:[side==='left'?png.width-20:20,png.height-40],
      border:[side==='left'?r.x+r.width-1:r.x,png.height-40],
      focusRing:[c.x+c.width/2,c.y-3]};
    const pixels=Object.fromEntries(Object.entries(points).map(([k,p])=>[k,{x:p[0],y:p[1],rgba:sample(...p)}]));
    // Include the complete 4px focus ring and one extra pixel. A larger crop
    // also includes the reference's form border at y=38 (host content).
    const x=Math.max(0,Math.floor(c.x-5)), y=Math.max(0,Math.floor(c.y-5));
    const crop=new PNG({width:Math.min(png.width-x,Math.ceil(c.width+10)),height:Math.min(png.height-y,Math.ceil(c.height+10))});
    PNG.bitblt(png,crop,x,y,crop.width,crop.height,0,0);
    const cropBytes=PNG.sync.write(crop);
    await writeFile(resolve(out,name+'-close.png'),cropBytes);
    return {file:name+'.png',sha256:createHash('sha256').update(bytes).digest('hex'),pixels,
      closeCrop:{file:name+'-close.png',sha256:createHash('sha256').update(cropBytes).digest('hex')}};
  };

  for (const [width,height] of [[800,600],[360,480]]) for (const theme of ['light','dark']) for (const side of ['right','left']) {
    const pair = {width,height,theme,side,panes:{}};
    for (const pane of ['mikui','shadcn']) {
      const reference=pane==='shadcn';
      await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
      await send('Page.navigate',{url:origin+(reference?'/reference?side='+side:'/?presentation=responsive&parity='+side)});
      await waitFor(reference?`!!window.sheetReference && !!document.querySelector('#open-${side}')`:'!!window.recipe','pane mounted');
      await evaluate(`(async()=>{
        document.documentElement.classList.toggle('dark',${theme==='dark'});
        if (!document.querySelector('link[data-sheet-tokens]')) {
          const link=document.createElement('link');link.rel='stylesheet';link.href=window.sheetTokensURL || '/tokens.css';link.dataset.sheetTokens='';
          await new Promise((ok,fail)=>{link.onload=ok;link.onerror=fail;document.head.append(link);});
        }
        document.body.style.background='var(--background)';document.body.style.color='var(--foreground)';
        window.events=[];
        for(const type of ['keydown','click','wheel']) document.addEventListener(type,e=>events.push({type,key:e.key,shift:e.shiftKey,trusted:e.isTrusted}),true);
      })()`);
      const panel=reference?'[data-slot=sheet-content]':`dialog[data-side=${side}]`;
      const close=reference?`${panel} > button`:`${panel} [data-sheet-close]`;
      const open=reference?`!!document.querySelector('${panel}[data-state=open]')`:`document.querySelector('${panel}').open`;
      // Reach the opener with trusted Tab before native Enter activation.
      for (let n=0;await active()!==(side==='left'?'Left':'Right') && n<10;n++) await key('Tab');
      assert.equal(await active(),side==='left'?'Left':'Right','Tab reaches opener');
      await key('Enter');
      await waitFor(open,'trusted Enter opens Sheet');
      // Let the pinned reference finish its default 500ms entry animation.
      await delay(650);
      const initial=await active();
      const order=reference?['Name','Keep editing','Close']:['Close','Name','Keep editing'];
      assert.equal(initial,order[0],pane+' initial focus');
      const forward=[],backward=[];
      for(let n=0;n<3;n++) {await key('Tab');forward.push(await active());}
      assert.deepEqual(forward,[order[1],order[2],order[0]],pane+' forward cycle');
      for(let n=0;n<3;n++) {await key('Tab',true);backward.push(await active());}
      assert.deepEqual(backward,[order[2],order[1],order[0]],pane+' reverse cycle');
      const ax=(await send('Accessibility.getFullAXTree')).nodes.filter(n=>!n.ignored);
      assert(ax.some(n=>n.role?.value==='dialog' && n.name?.value===side+' settings'),'named modal');
      assert(!ax.some(n=>n.role?.value==='button' && n.name?.value==='Before'),'background excluded from AX');
      for(let n=0;await active()!=='Close' && n<3;n++) await key('Tab');
      await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:side==='left'?width-20:20,y:height-40});
      await delay(200);
      const focused=await snapshot(panel,close,reference);
      assert(focused.close.active && focused.close.focusVisible,'keyboard-focused Close');
      const expectedWidth=width>=640?Math.min(384,width*.75):width*.75;
      assert.equal(focused.panel.rect.width,expectedWidth,pane+' declared sizing');
      assert.equal(focused.panel.rect.height,height);
      assert.equal(focused.panel.rect.y,0);
      assert.equal(focused.panel.rect.x,side==='left'?0:width-expectedWidth,'physical edge');
      const name=`${pane}-${side}-${theme}-${width}`;
      const screenshot=await capture(name,focused);
      // The new icon keeps the original native button's Enter/Space behavior.
      const keyboardClose=[];
      for (const activation of ['Enter',' ']) {
        await key(activation);await waitFor('!('+open+')','keyboard Close dismisses');await delay(400);
        assert.equal(await active(),side==='left'?'Left':'Right','keyboard Close restores opener');
        keyboardClose.push({key:activation,restored:true});
        await key('Enter');await waitFor(open,'keyboard Close reopens');await delay(650);
        for(let n=0;await active()!=='Close' && n<3;n++) await key('Tab');
      }
      // Resize the same open instance through the breakpoint/cap, including
      // fractional CSS widths. Focus and dismissal must use the live geometry.
      const resized=[];
      for (const next of [639,640,511,512,240,width]) {
        await send('Emulation.setDeviceMetricsOverride',{width:next,height,deviceScaleFactor:1,mobile:false});
        const w=next>=640?Math.min(384,next*.75):next*.75;
        await waitFor(`Math.abs(document.querySelector('${panel}').getBoundingClientRect().width-${w})<.02`,'live responsive width');
        const state=await snapshot(panel,close,reference);
        assert(Math.abs(state.panel.rect.x-(side==='left'?0:next-w))<.02,'resized physical edge');
        assert(state.close.active && state.close.focusVisible,'resize retains keyboard focus');
        resized.push({width:next,panel:state.panel.rect,close:state.close.rect});
      }
      const r=focused.panel.rect;
      await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:r.x+r.width/2,y:height-50});
      await send('Input.dispatchMouseEvent',{type:'mouseWheel',x:r.x+r.width/2,y:height-50,deltaX:0,deltaY:400});
      await delay(300);
      const scrolled=await snapshot(panel,close,reference);
      if(!reference) assert(scrolled.panel.scrollTop>0,'Mikui scrolls within viewport');
      else assert.equal(scrolled.panel.scrollTop,0,'reference preserves visible overflow');
      assert.deepEqual(scrolled.documentScroll,{x:0,y:0},'panel wheel does not move document');
      await key('Escape');
      await waitFor('!('+open+')','Escape closes');
      await delay(400);
      assert.equal(await active(),side==='left'?'Left':'Right','Escape restores opener');
      await key('Enter');await waitFor(open,'reopens');await delay(650);
      // Activate the actual Close control with trusted pointer input.
      await click(close);await waitFor('!('+open+')','Close dismisses');await delay(400);
      assert.equal(await active(),side==='left'?'Left':'Right','Close restores opener');
      // Preserve and measure the native-dialog vs Radix body-scroll policy.
      // A tall host is fixture setup; the scroll itself is trusted wheel input.
      await evaluate(`document.body.style.minHeight='1600px';scrollTo(0,0)`);
      const bodyBefore=await evaluate('document.body.style.overflow');
      await key('Enter');await waitFor(open,'tall host reopens');await delay(650);
      const outsideX=side==='left'?width-20:20;
      await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:outsideX,y:height-40});
      await send('Input.dispatchMouseEvent',{type:'mouseWheel',x:outsideX,y:height-40,deltaX:0,deltaY:400});
      await delay(300);
      const bodyScroll=await evaluate(`({x:scrollX,y:scrollY,overflow:getComputedStyle(document.body).overflow,inlineOverflow:document.body.style.overflow})`);
      if (!reference) {
        assert.equal(bodyScroll.inlineOverflow,bodyBefore,'Mikui preserves host body overflow');
        assert(bodyScroll.y>0,'Mikui preserves host body scrolling under the scrim');
      } else assert.equal(bodyScroll.y,0,'Radix locks body scrolling');
      await key('Escape');await waitFor('!('+open+')','tall host closes');await delay(400);
      assert.equal(await active(),side==='left'?'Left':'Right','tall host restores opener');
      assert.equal(await evaluate('document.body.style.overflow'),bodyBefore,'close restores body overflow');
      const events=await evaluate('events');
      assert(events.length && events.every(e=>e.trusted),'all observed input is trusted');
      assert(events.some(e=>e.key==='Tab'&&e.shift) && events.some(e=>e.key==='Escape') && events.some(e=>e.type==='click') && events.some(e=>e.type==='wheel'));
      pair.panes[pane]={initial,forward,backward,focused,scrolled,screenshot,keyboardClose,resized,bodyScroll,events,checks:'PASS'};
    }
    assert.deepEqual(pair.panes.mikui.focused.labels,pair.panes.shadcn.focused.labels,'identical content labels');
    const m=pair.panes.mikui, s=pair.panes.shadcn;
    const difference=(a,b)=>Object.fromEntries(Object.keys(a).map(k=>[k,a[k]-b[k]]));
    pair.delta={panel:difference(m.focused.panel.rect,s.focused.panel.rect),close:difference(m.focused.close.rect,s.focused.close.rect),
      scrollTop:m.scrolled.panel.scrollTop-s.scrolled.panel.scrollTop,
      pixels:Object.fromEntries(['panel','scrim','border','focusRing'].map(k=>[k,m.screenshot.pixels[k].rgba.map((v,i)=>v-s.screenshot.pixels[k].rgba[i])]))};
    for (const [part,delta] of Object.entries({panel:pair.delta.panel,close:pair.delta.close})) {
      assert(Object.values(delta).every(v=>Math.abs(v)<.02),part+' paired geometry matches');
    }
    for (const sample of ['panel','scrim','border','focusRing']) {
      assert(pair.delta.pixels[sample].every(v=>Math.abs(v)<=1),sample+' paired color matches');
    }
    const crops=await Promise.all([m,s].map(async pane=>PNG.sync.read(await readFile(resolve(out,pane.screenshot.closeCrop.file)))));
    assert.equal(crops[0].width,crops[1].width,'Close crop width');
    assert.equal(crops[0].height,crops[1].height,'Close crop height');
    let maxCloseChannelDelta=0,changedClosePixels=0,changedOutsideRingCorners=0;
    for(let i=0;i<crops[0].data.length;i+=4) {
      let changed=false,pixelDelta=0;
      for(let channel=0;channel<4;channel++) {
        const delta=Math.abs(crops[0].data[i+channel]-crops[1].data[i+channel]);
        maxCloseChannelDelta=Math.max(maxCloseChannelDelta,delta);pixelDelta=Math.max(pixelDelta,delta);changed ||= delta>0;
      }
      if(changed) changedClosePixels++;
      const x=(i/4)%crops[0].width,y=Math.floor(i/4/crops[0].width);
      const corner=(x<5 || x>=crops[0].width-5) && (y<5 || y>=crops[0].height-5);
      if(pixelDelta>1 && !corner) changedOutsideRingCorners++;
    }
    pair.delta.closeCrop={maxChannelDelta:maxCloseChannelDelta,changedPixels:changedClosePixels,changedOutsideRingCorners};
    // At 360px the native top-layer vs reference compositor differs at 2–5
    // antialiased outer-ring corner pixels (maximum measured channel delta 9).
    // Keep that small allowance separate from glyph/straight-edge paint.
    assert(maxCloseChannelDelta<=10 && changedClosePixels<=8 && changedOutsideRingCorners===0,
      'keyboard-focused Close crop matches within bounded ring-corner antialiasing');
    cases.push(pair);
    await writeFile(resolve(out,'report.json'),JSON.stringify({browser,checks:'RUNNING',cases},null,2)+'\n');
    console.log(`PASS ${side} ${theme} ${width}x${height}: width delta ${pair.delta.panel.width}px; scroll delta ${pair.delta.scrollTop}px`);
  }
  assert.deepEqual(browserErrors,[],'no browser exceptions or error logs');
  const sources=JSON.parse(await readFile(resolve(root,'examples/sheet-dom/reference/sources.json'),'utf8'));
  const artifacts={};
  for(const file of ['target/sheet-dom-pkg/sheet_dom_bg.wasm','target/sheet-reference/reference.js','target/sheet-reference/reference.css','target/sheet-reference/tokens.css',
    'examples/sheet-dom/index.html','examples/sheet-dom/src/lib.rs','crates/web/src/sheet.rs',
    'examples/sheet-dom/check.mjs','examples/sheet-dom/measure-parity.mjs','examples/sheet-dom/inline-resources.mjs']) {
    artifacts[file]=createHash('sha256').update(await readFile(resolve(root,file))).digest('hex');
  }
  await writeFile(resolve(out,'report.json'),JSON.stringify({browser,checks:'PASS',sources,artifacts,cases},null,2)+'\n');
}
