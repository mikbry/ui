// Exercise the complete anchored menu catalogue through trusted Chrome input.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(await readFile(new URL('./viewer-dropdown-menu-rows.json', import.meta.url)));
const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const rootItems = {
  demo: ['Profile', 'Billing', 'Settings', 'Team', 'Invite users', 'New Team', 'GitHub', 'Support', 'API', 'Log out'],
  basic: ['Profile', 'Billing', 'Settings', 'GitHub', 'Support', 'API'],
  submenu: ['Team', 'Invite users', 'New Team'],
  shortcuts: ['Profile', 'Billing', 'Settings', 'Log out'],
  icons: ['Profile', 'Billing', 'Settings', 'Log out'],
  checkboxes: ['Status Bar', 'Activity Bar', 'Panel'],
  'checkboxes-icons': ['Email notifications', 'SMS notifications', 'Push notifications'],
  'radio-group': ['Top', 'Bottom', 'Right'],
  'radio-icons': ['Credit Card', 'PayPal', 'Bank Transfer'],
  destructive: ['Edit', 'Share', 'Delete'],
  avatar: ['Account', 'Billing', 'Notifications', 'Sign Out'],
  complex: [
    'New File', 'New Folder', 'Open Recent', 'Save', 'Export', 'Show Sidebar', 'Show Status Bar',
    'Theme', 'Profile', 'Billing', 'Settings', 'Help & Support', 'Documentation', 'Sign Out',
  ],
  rtl: ['الحساب', 'الفريق', 'دعوة المستخدمين', 'فريق جديد', 'شريط الحالة', 'شريط النشاط', 'اللوحة',
    'أعلى', 'أسفل', 'يمين', 'يسار', 'تسجيل الخروج'],
};
const normalize = name => (name ?? '').replaceAll('…', '...').replace(/\s+/g,' ').trim();

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  async function state() {
    if(gpu) {
      return read("import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.debug_dropdown_menus()))");
    }
    return read(`(() => {
      const shown = el => {
        const {width,height}=el.getBoundingClientRect();
        return width>0 && height>0 && !el.closest('[hidden],[data-ending-style]')
          && getComputedStyle(el).visibility!=='hidden';
      };
      const panels=[...document.querySelectorAll('[role=menu]')].filter(shown);
      const describe = (el, layer) => {
        const {x,y,width,height}=el.getBoundingClientRect();
        const copy=el.cloneNode(true);
        copy.querySelectorAll('svg,[data-slot$=shortcut],[role=menu]').forEach(node=>node.remove());
        return {name: el.getAttribute('aria-label') || copy.textContent.trim(),
          x:x+width/2,y:y+height/2,width,height,layer,
          checked:el.getAttribute('aria-checked')==='true',
          disabled:el.getAttribute('aria-disabled')==='true'||el.hasAttribute('data-disabled'),
          focused:document.activeElement===el||el.hasAttribute('data-highlighted')};
      };
      const triggers=[...document.querySelectorAll('[data-slot=dropdown-menu-trigger]')]
        .filter(shown).map(el=>describe(el,null));
      const items=panels.flatMap((panel,index)=>[...panel.querySelectorAll('[role^=menuitem]')]
        .filter(el=>el.closest('[role=menu]')===panel && shown(el)).map(el=>describe(el,index)));
      const moving=panels.some(panel=>panel.closest('[data-starting-style]') ||
        panel.getAnimations().some(animation=>animation.playState==='running'));
      return {moving,layers:panels.map(el=>el.getBoundingClientRect().toJSON()),controls:[...triggers,...items]};
    })()`);
  }
  async function waitFor(match, label) {
    let current;
    for(let attempt=0;attempt<36;attempt++) {
      current=await state();
      if(match(current)) return current;
      await delay(50);
    }
    assert.fail(host+' '+label+' '+JSON.stringify(current));
  }
  const depth = count => waitFor(
    // A reference popup can still be moving from its initial transform.
    // Wait for final hit coordinates before crossing into a nested branch.
    s=>s.layers.length===count && !s.moving && (!gpu || s.openLayers===count),
    'expected '+count+' open layers',
  );
  const controls = (s, layer) => s.controls.filter(c=>c.layer===layer).sort((a,b)=>a.y-b.y);
  const matchItem = (s, name, layer=0) => controls(s,layer).find(c=>normalize(c.name)===name);
  const names = (s, layer=0) => controls(s,layer).map(c=>normalize(c.name));
  const item = async (name, layer=0) => {
    const current=await waitFor(s=>matchItem(s,name,layer), 'missing item '+name);
    return matchItem(current,name,layer);
  };
  const focused = async (name, layer=0) => waitFor(
    s=>matchItem(s,name,layer)?.focused===true, 'expected focus on '+name,
  );
  const canvasBounds = () => read("document.querySelector('canvas').getBoundingClientRect().toJSON()");
  async function input(control, hover=false) {
    assert.ok(control,host+' missing input target');
    const origin=gpu ? await canvasBounds() : {x:0,y:0};
    const x=control.x+origin.x, y=control.y+origin.y;
    if (hover && host==='reference') {
      // Model pointer travel inside the row as well as crossing its boundary.
      await cdp.send('Input.dispatchMouseEvent',{type:'mouseMoved',x:x-3,y});
      await read('new Promise(resolve=>requestAnimationFrame(()=>resolve(true)))');
    }
    await cdp.send('Input.dispatchMouseEvent',{type:'mouseMoved',x,y});
    if(!hover) {
      for(const type of ['mousePressed','mouseReleased']) {
        await cdp.send('Input.dispatchMouseEvent',{type,x,y,button:'left',clickCount:1});
      }
    }
  }
  async function key(key, windowsVirtualKeyCode, repeat=0) {
    for(let i=0;i<repeat+2;i++) {
      const type=i<=repeat ? 'keyDown' : 'keyUp';
      await cdp.send('Input.dispatchKeyEvent',{
        type,key,code:key===' ' ? 'Space' : key.length===1 ? 'Key'+key.toUpperCase() : key,
        windowsVirtualKeyCode,autoRepeat:i>0 && type==='keyDown',
        text:type==='keyDown' ? key==='Enter' ? '\r' : key.length===1 ? key : undefined : undefined,
      });
    }
  }
  async function size(width,height=1700) {
    await cdp.send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
    await delay(140);
  }
  async function open(id) {
    const current=await depth(0);
    // The language picker of the RTL row is a Select, not a menu.
    const triggers=controls(current,null).filter(c=>c.slot!=='select-trigger');
    assert.equal(triggers.length,rows.length,host+' trigger count');
    await input(triggers[rows.findIndex(row=>row.id===id)]);
    const menu=await depth(1);
    assert.deepEqual(names(menu),rootItems[id],host+' '+id+' root items');
    return menu;
  }
  async function escape(count=0) {
    await key('Escape',27);
    return depth(count);
  }
  const outside = async () => {
    await input({x:4,y:4});
    await depth(0);
  };
  const checked = async (name, expected, layer=0) => waitFor(
    s=>matchItem(s,name,layer)?.checked===expected, 'expected '+name+' checked='+expected,
  );

  await size(960);
  for(const {id} of rows) {
    const menu=await open(id);
    assert.ok(menu.layers[0].width>0 && menu.layers[0].height>0,host+' '+id+' has geometry');
    await escape();
  }

  await open('basic');
  assert.equal((await item('API')).disabled,true,host+' disabled item');
  await key('g',71);
  await focused('GitHub');
  await key('ArrowDown',40);
  await focused('Support');
  await key('Tab',9);
  await depth(0);

  await open('checkboxes');
  assert.equal((await item('Activity Bar')).disabled,true,host+' disabled checkbox');
  await checked('Status Bar',true);
  await input(await item('Status Bar'));
  await checked('Status Bar',false);
  await input(await item('Panel'));
  await checked('Panel',true);
  await escape();
  await open('checkboxes');
  await checked('Status Bar',false);
  await checked('Panel',true);
  if(host!=='reference') {
    await key('Home',36);
    await focused('Status Bar');
    await key(' ',32,3);
    await checked('Status Bar',true);
    await key('Enter',13,3);
    await checked('Status Bar',false);
  }
  await escape();

  await open('checkboxes-icons');
  await checked('SMS notifications',false);
  await input(await item('SMS notifications'));
  await checked('SMS notifications',true);
  await escape();

  for(const [id,initial,replacement] of [
    ['radio-group','Bottom','Right'],['radio-icons','Credit Card','PayPal'],
  ]) {
    await open(id);
    await checked(initial,true);
    await input(await item(replacement));
    await checked(replacement,true);
    await checked(initial,false);
    await escape();
    await open(id);
    await checked(replacement,true);
    await escape();
  }

  await open('submenu');
  await input(await item('Invite users'),true);
  assert.deepEqual(names(await depth(2),1),['Email','Message','More options','Advanced...'],host+' first submenu');
  await input(await item('More options',1),true);
  assert.deepEqual(names(await depth(3),2),['Calendly','Slack','Webhook'],host+' nested submenu');
  await input(await item('Slack',2),true);
  await escape(2);
  await input(await item('Team'));
  await depth(0);

  await open('complex');
  await input(await item('Open Recent'),true);
  assert.deepEqual(names(await depth(2),1),['Project Alpha','Project Beta','More Projects','Browse...']);
  await input(await item('More Projects',1),true);
  assert.deepEqual(names(await depth(3),2),['Project Gamma','Project Delta']);
  await outside();

  await open('destructive');
  await input(await item('Delete'));
  await depth(0);

  await open('rtl');
  await key('Home',36);
  await focused('الحساب');
  await key('ArrowLeft',37);
  const rtl = await depth(2);
  assert.deepEqual(names(rtl,1),['الملف الشخصي','الفوترة','الإعدادات'],host+' Arabic account submenu');
  assert.ok(rtl.layers[1].x<rtl.layers[0].x,host+' RTL submenu opens to the left');
  await outside();

  await size(360);
  for(const id of ['demo','complex','rtl']) {
    const current=await open(id);
    assert.ok(current.layers.every(l=>l.x>=-1 && l.x+l.width<=361),host+' '+id+' fits the narrow viewport');
    await escape();
  }
  if(gpu) {
    const trigger=controls(await depth(0),null)[rows.findIndex(row=>row.id==='basic')];
    await cdp.send('Emulation.setTouchEmulationEnabled',{enabled:true,maxTouchPoints:1});
    try {
      await cdp.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{x:trigger.x,y:trigger.y,id:1}]});
      await cdp.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]});
      assert.deepEqual(names(await depth(1)),rootItems.basic,host+' opens on touch');
    } finally {
      await cdp.send('Emulation.setTouchEmulationEnabled',{enabled:false});
    }
    await escape();

    // Scrolling an anchor fully out of the viewport dismisses its Core
    // layer and leaves visible controls usable.
    await size(640,550);
    await open('basic');
    await read('scrollTo(0,600)');
    const clipped=await depth(0);
    const clippedTrigger=controls(clipped,null)[rows.findIndex(row=>row.id==='basic')];
    assert.ok(!clippedTrigger.focused,host+' focus leaves the clipped anchor');
    const scrolled=await open('radio-group');
    const canvas=await canvasBounds();
    const panel=scrolled.layers[0];
    const triggerBounds=controls(scrolled,null)[rows.findIndex(row=>row.id==='radio-group')];
    assert.ok(panel.y+canvas.y>=0 && panel.y+panel.height+canvas.y<=550,host+' panel fits the scrolled viewport');
    assert.ok(Math.abs(panel.y-(triggerBounds.y+triggerBounds.height/2))<16,host+' panel follows its trigger after scrolling');
    await escape();

    await size(640,350);
    const complex=controls(await depth(0),null)[rows.findIndex(row=>row.id==='complex')];
    await read(`scrollTo(0,${complex.y-110})`);
    const tall=await open('complex');
    const popup=tall.layers[0];
    const beforeWheel=matchItem(tall,'Sign Out').y;
    assert.ok(beforeWheel>popup.y+popup.height,host+' last menu item starts below the scroll area');
    const scrollMenu = async () => {
      const origin=await canvasBounds();
      await cdp.send('Input.dispatchMouseEvent',{
        type:'mouseWheel',x:origin.x+popup.x+popup.width/2,y:origin.y+popup.y+popup.height/2,
        deltaX:0,deltaY:450,
      });
    };
    await scrollMenu();
    await waitFor(s=>matchItem(s,'Sign Out')?.y<beforeWheel,'wheel scrolls the tall menu');
    await key('Home',36);
    await focused('New File');
    await waitFor(s=>matchItem(s,'Sign Out')?.y>s.layers[0]?.y+s.layers[0]?.height,'Home reveals the top');
    const origin=await canvasBounds();
    const touchX=origin.x+popup.x+popup.width/2;
    const touchY=origin.y+popup.y+popup.height*0.75;
    await cdp.send('Emulation.setTouchEmulationEnabled',{enabled:true,maxTouchPoints:1});
    try {
      await cdp.send('Input.dispatchTouchEvent',{
        type:'touchStart',touchPoints:[{x:touchX,y:touchY,id:1}],
      });
      for(let i=1;i<=8;i++) {
        await cdp.send('Input.dispatchTouchEvent',{
          type:'touchMove',touchPoints:[{x:touchX,y:touchY-16*i,id:1}],
        });
      }
      await cdp.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]});
    } finally {
      await cdp.send('Emulation.setTouchEmulationEnabled',{enabled:false});
    }
    await waitFor(s=>matchItem(s,'Sign Out')?.y<beforeWheel,'touch scrolls the tall menu');
    await key('Home',36);
    await waitFor(s=>matchItem(s,'Sign Out')?.y>s.layers[0]?.y+s.layers[0]?.height,'Home reveals the top');
    await key('End',35);
    await waitFor(s=>{
      const last=matchItem(s,'Sign Out'), panel=s.layers[0];
      return last?.focused && last.y+last.height/2<=panel.y+panel.height;
    },'End reveals the focused bottom item');
    await key('Home',36);
    await focused('New File');
    await input(await item('Open Recent'),true);
    await depth(2);
    await scrollMenu();
    const parent=await depth(1);
    const hidden=matchItem(parent,'Open Recent');
    assert.ok(hidden.y+hidden.height/2<popup.y && !hidden.focused,host+' clipped submenu dismisses with focus recovery');
    await key('End',35);
    await focused('Sign Out');
    await escape();
  }
  console.log('Verified Dropdown Menu', host);
}

try {
  const requested = process.argv.slice(2);
  for(const [host,path] of Object.entries(hosts)) {
    if(requested.length && !requested.includes(host)) continue;
    if(process.env.VIEWER_HOST && host!==process.env.VIEWER_HOST) continue;
    await withPage(`http://127.0.0.1:${port}/${path}?component=dropdown-menu&lang=ar`,cdp=>verify(cdp,host));
  }
} finally {
  closeServer();
}
