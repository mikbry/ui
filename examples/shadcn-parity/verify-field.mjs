import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';
import {PANES, compare, presses, snapshot} from './switch-page.mjs';

const hosts = PANES;
const rows = JSON.parse(readFileSync(new URL('./viewer-field-rows.json',import.meta.url)));
const height = rows.reduce((sum,row) => sum + row.height,0) + 16;
const labels = ['Payment Method','Username','Feedback','Department','Price Range','Address Information',
  'Show these items on the desktop','Subscription Plan','Multi-factor authentication','Compute Environment',
  'Responses','طريقة الدفع','Profile'];
// The reference's snapshot of the Switch row, by width.
const expected = new Map();
const press = async (cdp, point) => {
  for(const type of ['mousePressed','mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent',{type,...point,clickCount:1,button:'left'});
  }
  await delay(100);
};

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp,expression,{awaitPromise:true});
  const canvas = name => read("import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m."+name+"()))");
  const elements = async () => gpu ? canvas('debug_example_elements') : read(`[...document.querySelectorAll('label,legend,button,p,span,[data-slot=field-label],input,textarea')].map(e=>{
    const {x,y,width,height}=e.getBoundingClientRect();
    return {x,y,width,height,kind:e.localName,text:e.value||e.textContent.trim()};
  })`);
  async function controls() {
    if (gpu) return canvas('debug_example_controls');
    return read(`[...document.querySelectorAll('input:not([type=hidden]),textarea,select,[role=radio],[role=switch],[role=checkbox],[role=combobox]')].map(e=>{
      const {x,y,width,height}=e.getBoundingClientRect();
      let kind=e.role || e.localName;
      if(e.type==='radio') kind='radio';
      if(e.type==='checkbox' && kind!=='switch') kind='checkbox';
      return {id:e.id,kind,checked:e.checked??(e.ariaChecked==='true'),disabled:e.disabled||e.ariaDisabled==='true',
        placeholder:e.placeholder,x,y,width,height};
    }).filter(e=>e.width>2&&e.height>2)`);
  }
  async function click(e) {
    assert.ok(e, host+' missing control');
    const x=e.x+e.width/2, y=e.y+e.height/2;
    // Both at once: a late release is a long press, which chooses in a list.
    await Promise.all(['mousePressed','mouseReleased'].map(type =>
      cdp.send('Input.dispatchMouseEvent',{type,x,y,clickCount:1,button:'left'})));
    await delay(100);
  }
  async function key(key, windowsVirtualKeyCode) {
    for(const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent',{type,key,code:key===' '?'Space':key,windowsVirtualKeyCode,
        text: type==='keyDown' && key.length===1 ? key : undefined});
    }
    await delay(75);
  }
  for(const width of [840,320]) {
    await cdp.send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
    await delay(520);
    const theirs=expected.get(width);
    const mine=()=>snapshot(cdp,host,'switch',host==='reference'?undefined:theirs);
    compare(await mine(),theirs,host+' switch at '+width);
    await presses(mine,point=>press(cdp,point),theirs,host+' switch at '+width);
    const all=await elements();
    const fields=await controls();
    let top=0;
    for(const [i,row] of rows.entries()) {
      const match=all.find(e=>e.text===labels[i] && e.y>=top && e.y<top+row.height);
      assert.ok(match,host+' missing '+labels[i]+' in '+row.id);
      assert.ok(match.width>0 && match.height>0 && match.x>=-1 && match.x+match.width<=width+1,
        host+' label overflow '+JSON.stringify(match));
      top+=row.height;
    }
    for(const id of ['username','password','feedback','street','city','zip','name','checkout-7j9-cvv','checkout-7j9-cvv-rtl']) {
      const e=fields.find(e=>e.id===id);
      assert.ok(e && e.x>=-1 && e.x+e.width<=width+1 && e.width>35,host+' input bounds '+id+' '+JSON.stringify(e));
    }
    const name=fields.find(e=>e.id==='name');
    const caption=all.find(e=>e.text==='Name');
    assert.equal(name.y>caption.y+caption.height,width===320,host+' responsive layout at '+width);
    const region=all.filter(e=>e.kind==='button' && (e.text==='Submit'||e.text==='Cancel')).slice(-2);
    assert.equal(region.length,2);
    assert.equal(Math.abs(region[1].y-region[0].y)>10,width===320,host+' responsive actions at '+width);
    if(!gpu) {
      assert.equal(await read("document.getElementById('password').type"),'password');
      assert.equal(await read("document.getElementById('username').labels[0].textContent.trim()"),'Username');
    }
    if(width===840) continue;

    const byId=id=>fields.find(e=>e.id===id);
    await click(byId('username'));
    await key('m',77);
    assert.ok((await elements()).some(e=>e.kind==='input' && e.text==='m'),host+' username edit');
    await click(byId('feedback'));
    await key('f',70);
    if (!gpu) assert.equal(await read("document.getElementById('feedback').value"),'f',host+' feedback');
    const department = gpu
      ? fields.find(e=>e.kind==='select' && e.example==='select')
      : await read(`(()=>{const e=document.querySelector('[data-example=select] [data-slot=select-trigger], .sample-id-select [data-slot=select-trigger]');
          const {x,y,width,height}=e.getBoundingClientRect();return {x,y,width,height}})()`);
    await click(department);
    if(gpu) {
      await key('ArrowDown',40);
      await key('Enter',13);
      assert.equal((await controls()).find(e=>e.kind==='select' && e.example==='select').value,'engineering',host+' department');
    } else {
      // The menu opens with an animation: press the option once it is still.
      let option, last;
      for(const end=Date.now()+5000; Date.now()<end; last=option) {
        option=await read(`(()=>{const e=[...document.querySelectorAll('[data-slot=select-content][data-open] [role=option]')].find(e=>e.textContent.includes('Engineering'));
          if(!e) return null; const {x,y,width,height}=e.getBoundingClientRect();return {x,y,width,height}})()`);
        if(option && JSON.stringify(option)===JSON.stringify(last)) break;
        await delay(100);
      }
      await click(option);
      const chosen=()=>read("document.querySelector(':is([data-example=select],.sample-id-select) [data-slot=select-value]').textContent.trim()");
      for(const end=Date.now()+2000; Date.now()<end && await chosen()!=='Engineering';) await delay(50);
      assert.equal(await chosen(),'Engineering',host+' department');
      assert.equal(await read("document.querySelectorAll(':is([data-example=select],.sample-id-select) select:not([aria-hidden=true])').length"),
        0,host+' department is not a native select');
    }
    const boxes=async()=> (await controls()).filter(e=>e.kind==='checkbox');
    const initial=await boxes();
    assert.equal(initial.length,10,host+' checkbox count');
    assert.equal(initial[0].checked,true,host+' same address');
    assert.equal(initial[6].disabled,true,host+' locked push option');
    await click(initial[1]);
    assert.equal((await boxes())[1].checked,true,host+' hard disks');
    await click(initial[6]);
    assert.equal((await boxes())[6].checked,true,host+' disabled push preserved');
    await click(initial[8]);
    assert.equal((await boxes())[8].checked,true,host+' email updates');
    if (gpu) {
      const radio=fields.find(e=>e.kind==='radio_group');
      await click(radio);
      assert.equal((await controls()).find(e=>e.kind==='radio_group').selected,1,host+' yearly');
    } else {
      const plans=async()=> (await controls()).filter(e=>e.kind==='radio').slice(0,3);
      await click((await plans())[1]);
      assert.equal((await plans())[1].checked,true,host+' yearly');
    }
    const toggle=async()=> (await controls()).find(e=>e.kind===(gpu?'toggle':'switch'));
    await click(await toggle());
    assert.equal((await toggle()).checked,true,host+' switch on');
    await key(' ',32);
    assert.equal((await toggle()).checked,false,host+' switch off');
    const cards=async()=> (await controls()).filter(e=>e.kind==='radio').slice(-2);
    await click((await cards())[1]);
    assert.equal(String((await cards())[1].checked),'true',host+' virtual machine');
    await key('ArrowLeft',37);
    assert.equal(String((await cards())[0].checked),'true',host+' kubernetes');
    await click(byId('name'));
    await key('z',90);
    assert.ok((await elements()).some(e=>e.kind==='input' && e.text==='z'),host+' last row editable');
  }
  console.log('Verified Field',host);
}

try {
  await withPage('http://127.0.0.1:'+port+'/'+hosts.reference+'?component=field',async cdp=>{
    for(const width of [840,320]) {
      await cdp.send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
      await delay(520);
      const found=await snapshot(cdp,'reference','switch');
      assert.equal(found.switches.length,1,'reference switch');
      expected.set(width,found);
    }
  });
  for(const host of process.argv.length>2 ? process.argv.slice(2) : Object.keys(hosts)) {
    const url='http://127.0.0.1:'+port+'/'+hosts[host]+'?component=field';
    await withPage(url,cdp=>verify(cdp,host));
    await withPage(url+'&lang=he&theme=dark',async cdp=>{
      await cdp.send('Emulation.setDeviceMetricsOverride',{width:360,height,deviceScaleFactor:1,mobile:false});
      await delay(500);
      const hebrew=await evaluate(cdp, host==='gpu'
        ? "import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.debug_example_elements()).some(e=>e.text==='אמצעי תשלום'))"
        : "document.body.textContent.includes('אמצעי תשלום')",{awaitPromise:true});
      assert.ok(hebrew,host+' Hebrew checkout');
    });
  }
} finally { closeServer(); }
