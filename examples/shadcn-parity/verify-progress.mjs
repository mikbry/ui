// Check the four documented Progress examples through the real Chrome surfaces.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = JSON.parse(readFileSync(new URL('./viewer-progress-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const locale = {
  en: {label: 'Upload progress', value: '56%', direction: 'ltr'},
  ar: {label: 'تقدم الرفع', value: '٥٦%', direction: 'rtl'},
  he: {label: 'התקדמות העלאה', value: '56%', direction: 'rtl'},
};
const languages = {en: 'English', he: 'Hebrew (עברית)'};
const codes = {Tab: 9, End: 35, Home: 36, ArrowLeft: 37, ArrowRight: 39};
const rowSelector = row => `[data-example="${row}"], .sample-id-${row}`;

async function verify(cdp, host, width, theme) {
  const gpu = host === 'gpu';
  const reference = host === 'reference';
  const context = `${host} ${width}px`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = expression => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>${expression})`);

  async function until(probe, condition, message) {
    const expires = Date.now() + 3500;
    let result;
    let error;
    do {
      try {
        result = await probe();
        error = undefined;
      } catch (reason) {
        result = undefined;
        error = reason;
      }
      if (condition(result)) return result;
      await delay(35);
    } while (Date.now() < expires);
    assert.fail(`${context} ${message}: ${error ?? JSON.stringify(result)}`);
  }

  async function key(key) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, windowsVirtualKeyCode: codes[key] ?? key.toUpperCase().charCodeAt(0),
        text: type === 'keyDown' && key.length === 1 ? key : undefined,
      });
    }
  }

  function center(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${context} control hit bounds`);
    return {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
  }

  const mouse = (type, point, held = false) => cdp.send('Input.dispatchMouseEvent', {
    type, ...point, button: type === 'mouseMoved' ? 'none' : 'left', buttons: held ? 1 : 0,
    clickCount: type === 'mouseMoved' ? undefined : 1,
  });
  async function click(point) {
    await mouse('mouseMoved', point);
    await mouse('mousePressed', point, true);
    await mouse('mouseReleased', point);
  }

  async function state(row) {
    if (gpu) {
      return canvas(`(() => {
        const parts=JSON.parse(m.debug_example_controls()).filter(item=>item.example===${JSON.stringify(row)});
        const origin=document.querySelector('canvas').getBoundingClientRect();
        const rect=item=>item && {...item, x:item.x+origin.x, y:item.y+origin.y};
        const pick=slot=>rect(parts.find(item=>item.slot===slot));
        const root=pick('progress');
        const thumb=pick('slider-thumb');
        const [fx,fy]=Array.from(m.debug_focused_control_center());
        return root && {
          value:Number(root.value), direction:root.direction, name:root.label, track:pick('progress-track'),
          indicator:pick('progress-indicator'), label:pick('progress-label'), percentage:pick('progress-value'),
          sliderTrack:pick('slider-track'), thumb,
          sliderValue:thumb && Number(thumb.value),
          sliderFocus:thumb && (thumb.focused || Math.abs(fx+origin.x-thumb.x-thumb.width/2)<=1 &&
            Math.abs(fy+origin.y-thumb.y-thumb.height/2)<=1),
        };
      })()`);
    }
    return read(`(() => {
      const sample=document.querySelector(${JSON.stringify(rowSelector(row))});
      const root=sample?.querySelector('[data-slot="progress"][role="progressbar"]');
      if (!root) return null;
      const part=(slot,parent=root)=>parent.querySelector('[data-slot="'+slot+'"]');
      const rect=el=>el && {...el.getBoundingClientRect().toJSON(), text:el.textContent.trim()};
      const slider=sample.querySelector('[role="slider"],input[type="range"]');
      const labels=(root.getAttribute('aria-labelledby') ?? '').split(/\\s+/u)
        .map(id=>document.getElementById(id)?.textContent.trim()).filter(Boolean);
      return {
        value:Number(root.getAttribute('aria-valuenow')), direction:getComputedStyle(root).direction,
        name:root.getAttribute('aria-label') || labels.join(' '),
        minimum:Number(root.getAttribute('aria-valuemin')), maximum:Number(root.getAttribute('aria-valuemax')),
        track:rect(part('progress-track')), indicator:rect(part('progress-indicator')),
        label:rect(part('progress-label')), percentage:rect(part('progress-value')),
        sliderTrack:rect(part('slider-track',sample)), thumb:rect(part('slider-thumb',sample)),
        sliderValue:slider && Number(slider.getAttribute('aria-valuenow') ?? slider.value),
        sliderFocus:slider===document.activeElement,
      };
    })()`);
  }

  async function observeDemoTimer() {
    // withPage waits for startup to settle, so observe a fresh document before mount.
    const source = `(() => {
      const trace=[];
      window.progressTimerTrace=trace;
      let api;
      let importing=false;
      function current() {
        if (${gpu}) {
          if (!importing && document.querySelector('#mikui-canvas')) {
            importing=true;
            import('/pkg-canvas/shadcn_parity.js').then(module=>{api=module});
          }
          if (!api) return {};
          const parts=JSON.parse(api.debug_example_controls()).filter(item=>item.example==='demo');
          const get=slot=>parts.find(item=>item.slot===slot);
          return {value:get('progress')?.value,
            fraction:get('progress-indicator')?.width/get('progress-track')?.width};
        }
        const sample=document.querySelector(${JSON.stringify(rowSelector('demo'))});
        const width=slot=>sample?.querySelector('[data-slot="'+slot+'"]')?.getBoundingClientRect().width;
        return {value:sample?.querySelector('[role="progressbar"]')?.getAttribute('aria-valuenow'),
          fraction:width('progress-indicator')/width('progress-track')};
      }
      function sample() {
        try {
          const {value,fraction}=current();
          if (value!=null) {
            if (trace.at(-1)?.value!==Number(value)) trace.push({value:Number(value),at:performance.now()});
            if (Number.isFinite(fraction)) {
              const sample=trace.at(-1);
              sample.fraction=fraction;
              if (sample.value===66 && fraction>0.14 && fraction<0.65) sample.interpolated=true;
              if (sample.value===66 && Math.abs(fraction-0.66)<0.001) sample.finished=performance.now();
            }
          }
        } catch { /* The canvas module is present before Wasm initialization. */ }
        if (!trace.at(-1)?.finished) requestAnimationFrame(sample);
      }
      sample();
    })()`;
    await cdp.send('Page.enable');
    const {identifier} = await cdp.send('Page.addScriptToEvaluateOnNewDocument', {source});
    const previousOrigin = await read('performance.timeOrigin');
    await cdp.send('Page.reload');
    await waitForPaneReload(cdp, previousOrigin);
    const trace = await until(() => read('window.progressTimerTrace'), sample => sample?.at(-1)?.finished,
      'the mounted Preview progresses to 66');
    await cdp.send('Page.removeScriptToEvaluateOnNewDocument', {identifier});
    assert.deepEqual(trace.map(sample => sample.value), [13, 66], `${context} Preview starts at 13, then becomes 66`);
    assert.ok(Math.abs(trace[0].fraction - 0.13) < 0.015, `${context} initial Preview fill is visibly 13%`);
    assert.ok(trace[1].interpolated, `${context} the indicator paints intermediate widths after the accessible value changes`);
    const elapsed = trace[1].at - trace[0].at;
    assert.ok(elapsed >= 360 && elapsed <= 1100, `${context} Preview transition occurs around 500ms (measured ${elapsed}ms)`);
  }

  const targetWidth = row => row === 'demo' ? (width - 16) * 0.6 : Math.min(width - 16, 384);
  function filled(part, value) {
    if (!part?.track || part.value !== value) return false;
    if ((part.indicator?.width ?? 0) <= 0.1) return value === 0;
    return Math.abs(part.indicator.width - part.track.width * value / 100) <= 1.5;
  }

  async function checkBar(row, value, language = 'en') {
    const item = await until(() => state(row), part => filled(part, value), `${row} fill represents ${value}%`);
    const {track, indicator} = item;
    assert.ok(Math.abs(track.width - targetWidth(row)) <= 1.5, `${context} ${row} responsive track width (${track.width}px)`);
    assert.ok(track.x >= 0 && track.x + track.width <= width + 1 && track.height > 0,
      `${context} ${row} track fits within the pane`);
    assert.ok(Math.abs(track.height - 4) <= 1, `${context} ${row} uses the 4px track`);
    assert.equal(item.direction, locale[language].direction, `${context} ${row} base direction`);
    if (!gpu) {
      assert.equal(item.minimum, 0, `${context} ${row} accessible minimum`);
      assert.equal(item.maximum, 100, `${context} ${row} accessible maximum`);
    }
    if (value > 0) {
      const fillEdge = language === 'en' ? indicator.x : indicator.x + indicator.width;
      const trackEdge = language === 'en' ? track.x : track.x + track.width;
      assert.ok(Math.abs(fillEdge - trackEdge) <= 1.5 && indicator.height > 0,
        `${context} ${row} fill starts at the logical leading edge (${JSON.stringify({track, indicator})})`);
    }
    if (row === 'label' || row === 'rtl') {
      assert.equal(item.label?.text, locale[language].label, `${context} ${row} label`);
      assert.equal(item.name, locale[language].label, `${context} ${row} accessible name`);
      const mark = !reference && language === 'ar' ? '\u061c' : '';
      assert.equal(item.percentage?.text, mark + locale[language].value, `${context} ${row} value text`);
      assert.equal(item.label.x < item.percentage.x, language === 'en', `${context} ${row} label/value inline order`);
    }
    return item;
  }

  async function sliderValue(expected) {
    const condition = typeof expected === 'number' ? value => value === expected : expected;
    const part = await until(() => state('controlled'), item => item && condition(item.sliderValue) &&
      item.value === item.sliderValue && filled(item, item.sliderValue), `controlled progress follows slider ${expected}`);
    assert.ok(part.sliderFocus, `${context} the slider stays focused`);
    return part;
  }

  async function chooseLanguage(language) {
    const previousOrigin = reference ? null : await read('performance.timeOrigin');
    const name = languages[language];
    if (gpu) {
      const picker = () => canvas(`(() => {
        const item=JSON.parse(m.debug_example_controls()).find(item=>item.id==='language-selector');
        if (!item) return null;
        const origin=document.querySelector('canvas').getBoundingClientRect();
        const rect=r=>({...r,x:r.x+origin.x,y:r.y+origin.y});
        return {...rect(item),rows:item.rows?.map(rect)};
      })()`);
      await click(center(await until(picker, item => item?.width > 0, 'language picker')));
      const opened = await until(picker, item => item?.open && item.rows?.some(row => row.label === name), `language option ${name}`);
      await click(center(opened.rows.find(row => row.label === name)));
    } else if (reference) {
      const picker = await read('document.querySelector("[data-name=language-selector]")?.getBoundingClientRect().toJSON()');
      await click(center(picker));
      const option = await until(() => read(`new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
        const node=Array.from(document.querySelectorAll('[role="option"]'))
          .find(node=>node.textContent.trim()===${JSON.stringify(name)});
        const rect=node?.getBoundingClientRect();
        done(rect && node.contains(document.elementFromPoint(rect.x+rect.width/2, rect.y+rect.height/2)) ? rect.toJSON() : null);
      })))`), rect => rect?.width > 0, `language option ${name}`);
      await click(center(option));
    } else {
      await read('document.querySelector("select#language-selector, #language-selector select").focus()');
      await key(name[0].toLowerCase());
    }
    if (!reference) await waitForPaneReload(cdp, previousOrigin, language);
    await until(() => state('rtl'), item => item?.label?.text === locale[language].label &&
      item.direction === locale[language].direction, `${name} shows the translated label and direction`);
    await checkBar('rtl', 56, language);
  }

  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await observeDemoTimer();
  assert.equal(await read('document.documentElement.classList.contains("dark") || document.body.classList.contains("dark")'),
    theme === 'dark', `${context} ${theme} theme is active`);
  await checkBar('demo', 66);
  await checkBar('label', 56);
  const initial = await checkBar('controlled', 50);
  assert.equal(initial.sliderValue, 50, `${context} Controlled starts halfway`);
  assert.ok(Math.abs(initial.sliderTrack.x - initial.track.x) <= 1 &&
    Math.abs(initial.sliderTrack.width - initial.track.width) <= 1,
    `${context} Controlled slider and progress tracks share inline bounds`);
  const gap = initial.sliderTrack.y - initial.track.y - initial.track.height;
  assert.ok(Math.abs(gap - 16) <= 1, `${context} Controlled has a 16px gap between tracks (measured ${gap}px)`);
  await checkBar('rtl', 56, 'ar');

  await key('Tab');
  await until(() => state('controlled'), item => item?.sliderFocus, 'Tab reaches the slider');
  for (const [press, value] of [['Home', 0], ['ArrowRight', 1], ['End', 100], ['ArrowLeft', 99]]) {
    await key(press);
    await sliderValue(value);
  }

  const {sliderTrack} = await state('controlled');
  assert.ok(sliderTrack?.width > 0, `${context} real slider track`);
  const point = ratio => ({x: sliderTrack.x + sliderTrack.width * ratio, y: center(sliderTrack).y});
  await click(point(0.001));
  await sliderValue(0);
  await click(point(0.999));
  await sliderValue(100);
  await click(point(0.75));
  const selected = await sliderValue(value => value >= 72 && value <= 78);
  const thumb = center(selected.thumb);
  await mouse('mouseMoved', thumb);
  await mouse('mousePressed', thumb, true);
  await mouse('mouseMoved', point(0.25), true);
  await mouse('mouseReleased', point(0.25));
  const dragged = await sliderValue(value => value >= 22 && value <= 28);
  await key('ArrowRight');
  await sliderValue(dragged.sliderValue + 1);

  await chooseLanguage('he');
  await chooseLanguage('en');
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const [width, theme] of [[840, 'light'], [320, 'dark']]) {
      const params = new URLSearchParams({component: 'progress', theme});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, width, theme));
    }
    console.log('Verified Progress', host);
  }
} finally {
  closeServer();
}
