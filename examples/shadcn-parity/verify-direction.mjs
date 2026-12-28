import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin='http://127.0.0.1:'+port;
try {
  for (const [lang,dir,label] of [
    ['ar','rtl','نسيت كلمة المرور؟'],['he','rtl','שכחת את הסיסמה?'],['en','ltr','Forgot your password?'],
  ]) {
    for(const host of ['mikui.html','webgpu.html']){
      await withPage(origin+'/'+host+'?component=direction&lang='+lang,async cdp=>{
        await cdp.send('Emulation.setDeviceMetricsOverride',{width:320,height:560,deviceScaleFactor:1,mobile:false});
        await delay(350);
        if(host==='webgpu.html'){
          assert.equal(await evaluate(cdp,"document.querySelector('[data-mikui-canvas-link]').getAttribute('aria-label')"),label);
        } else {
          assert.equal(await evaluate(cdp,`document.querySelector('[dir=${dir}]:not(.select-positioner,.select-content)').textContent.includes(${JSON.stringify(label)})`),true);
        }
      });
    }
  }
  await withPage(origin+'/viewer-reference/index.html?component=direction',async cdp=>{
    await delay(250);
    assert.ok(await evaluate(cdp,"document.querySelector('[dir=rtl]').textContent.includes('نسيت كلمة المرور؟')"));
  });
  console.log('Verified Direction and localized links');
} finally {closeServer();}
