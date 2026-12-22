// Drive all documented questionnaires using real Chrome keyboard and pointer input.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let contentHeight = 0;
for (const row of JSON.parse(readFileSync(new URL('./viewer-questionnaire-rows.json', import.meta.url)))) {
  rows.set(row.id, {top: contentHeight, ...row});
  contentHeight += row.height;
}
const requestedRows = new Set((process.env.QUESTIONNAIRE_ROWS ?? '').split(',').filter(Boolean));
const requestedWidth = Number(process.env.QUESTIONNAIRE_WIDTH ?? 0);
const panelSelector = ':is([data-slot="dialog-content"][data-open],dialog[open])';
const notifications = ':is(#notifications [role="status"], #notifications li, [data-sonner-toast], .mikui-toast-viewport li)';
const codes = {Tab: 9, Enter: 13, Escape: 27, ' ': 32, PageDown: 34, End: 35, Home: 36, ArrowRight: 39, ArrowDown: 40};
const normalize = text => String(text ?? '').replace(/\s+/gu, ' ').trim();
const textIs = (item, expected) => item?.name === expected || item?.name.startsWith(expected + ' ');
const checked = value => value === true || value === 'true';
const selector = row => `:is([data-example="${row}"], .sample-id-${row})`;

async function verify(cdp, host, width, theme, scenario = 'standard') {
  const viewportHeight = scenario === 'short-dialog' ? 320 : 800;
  const gpu = host === 'gpu';
  const context = `${host} ${width}×${viewportHeight} ${scenario}`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = expression => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>${expression})`);

  async function until(probe, condition, message) {
    const expires = Date.now() + 3100;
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

  async function state(row) {
    if (gpu) {
      const {parts, origin, focus} = await canvas(`({
        parts: JSON.parse(m.debug_example_controls()).filter(item=>item.example===${JSON.stringify(row)}),
        origin: document.querySelector('canvas').getBoundingClientRect().toJSON(),
        focus: Array.from(m.debug_focused_control_center()),
      })`);
      const rect = item => ({...item, x: item.x + origin.x, y: item.y + origin.y});
      const slots = slot => parts.filter(item => item.slot === slot && item.width > 0 && item.height > 0);
      const focused = item => item.focused ?? (Math.abs(focus[0] - item.x - item.width / 2) <= 1 &&
        Math.abs(focus[1] - item.y - item.height / 2) <= 1);
      const describe = item => ({...rect(item), name: normalize(item.label ?? item.text), focused: focused(item),
        checked: checked(item.checked), disabled: checked(item.disabled) || checked(item.disabledState)});
      const label = slot => normalize(slots(slot)[0]?.text ?? slots(slot)[0]?.label);
      const progress = slots('questionnaire-progress')[0];
      return {
        title: label('questionnaire-title'), error: label('questionnaire-error'),
        status: label('questionnaire-status') || normalize(parts.find(item => item.role === 'status')?.text),
        progress: progress && {text: normalize(progress.text ?? progress.label), value: progress.value, max: progress.max},
        choices: slots('questionnaire-choice').map(describe),
        buttons: parts.filter(item => item.kind === 'button' || item.role === 'button')
          .filter(item => item.width > 0 && item.height > 0 && item.slot !== 'questionnaire-choice').map(describe),
        inputs: parts.filter(item => item.kind === 'input' && item.width > 0 && item.height > 0).map(describe),
        shortcuts: slots('questionnaire-choice-shortcut').map(item => normalize(item.text ?? item.label)),
        motion: slots('questionnaire-item')[0],
        dialogFocus: slots('dialog-content').some(focused),
        panel: slots('dialog-content').map(rect)[0],
        viewport: slots('questionnaire-viewport').map(rect)[0],
      };
    }
    return read(`(() => {
      const row=document.querySelector(${JSON.stringify(selector(row))});
      const modal=${row === 'dialog'} ? document.querySelector(${JSON.stringify(panelSelector)}) : null;
      const form=(modal || row)?.querySelector('[data-slot="questionnaire"]');
      const clean=text=>(text??'').replace(/\\s+/gu,' ').trim();
      const visible=el=>Boolean(el && el.getClientRects().length &&
        !el.closest('[hidden],[data-ending-style]') && getComputedStyle(el).visibility!=='hidden');
      const all=(scope,query)=>Array.from(scope?.querySelectorAll(query)??[]).filter(visible);
      const part=(name,scope=form)=>all(scope,'[data-slot="questionnaire-'+name+'"]')[0];
      const attr=(el,n)=>el?.getAttribute(n);
      const describe=el=>({
        ...el.getBoundingClientRect().toJSON(), id:el.id,
        name:clean(el.getAttribute('aria-label')||el.innerText), slot:attr(el,'data-slot'),
        disabled:el.disabled||attr(el,'aria-disabled')==='true'||el.hasAttribute('data-disabled'),
        focused:document.activeElement===el, placeholder:el.placeholder,
      });
      const choices=all(form,'[data-slot="questionnaire-choice"]').map(el=>{
        const native=el.querySelector('input');
        const copy=el.querySelector('[data-slot="questionnaire-choice-label"]');
        return {...describe(el),name:clean(copy?.innerText || attr(el,'aria-label') || el.innerText),
          checked:native?.checked??(attr(el,'aria-checked')==='true'||el.hasAttribute('data-checked')),
          focused:document.activeElement===el || document.activeElement===native,
          disabled:native?.disabled||el.hasAttribute('data-disabled')||attr(el,'aria-disabled')==='true',
        };
      });
      const progress=part('progress');
      const item=part('title')?.closest('[data-slot="questionnaire-item"]');
      const motion=item && {opacity:Number(getComputedStyle(item).opacity),
        running:item.getAnimations().some(animation=>animation.playState==='running'),
        animationName:getComputedStyle(item).animationName};
      const buttons=[...new Set([...all(row,'button,[role="button"]'),...all(modal,'button,[role="button"]')])]
        .filter(el=>!el.closest('[data-slot="questionnaire-choice"]')).map(describe);
      return {
        title:clean(part('title')?.innerText), error:clean(part('error')?.innerText),
        status:clean(part('status',row)?.innerText || all(row,'[role="status"]').find(el=>!el.closest('[data-slot="questionnaire-progress"]'))?.innerText),
        progress:progress&&{text:clean(progress.innerText),value:attr(progress,'aria-valuenow'),max:attr(progress,'aria-valuemax')},
        choices, buttons,
        inputs:all(form,'input:not([type="radio"],[type="checkbox"],[type="hidden"]),textarea')
          .map(el=>({...describe(el),value:el.value})),
        shortcuts:all(form,'[data-slot="questionnaire-choice-shortcut"]').map(el=>clean(el.innerText)),
        motion,
        dialogFocus:modal?.contains(document.activeElement),
        panel:modal?.getBoundingClientRect().toJSON(),
        viewport:modal?.querySelector('[data-slot="questionnaire-viewport"]')?.getBoundingClientRect().toJSON(),
      };
    })()`);
  }

  const wait = (row, predicate, message) => until(() => state(row), result => result && predicate(result), `${row} ${message}`);

  async function gotoRow(row) {
    const {top, height} = rows.get(row);
    await read(`scrollTo(0, ${Math.max(0, top - Math.floor((viewportHeight - height) / 2))})`);
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
  }

  function center(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${context} control hit bounds`);
    const x = rect.x + rect.width / 2;
    const y = rect.y + rect.height / 2;
    assert.ok(rect.x >= -1 && rect.x + rect.width <= width + 1 && y >= 0 && y < viewportHeight,
      `${context} ${rect.name} is reachable in the viewport (${x}, ${y})`);
    return {x, y};
  }

  async function click(rect) {
    const point = center(rect);
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
    }
  }

  async function keyEvent(type, key, modifiers = 0, repeat = false) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, modifiers, autoRepeat: repeat && type === 'keyDown', code: key === ' ' ? 'Space' : key.length === 1 ?
        (/\d/u.test(key) ? 'Digit' + key : 'Key' + key.toUpperCase()) : key,
      windowsVirtualKeyCode: codes[key] ?? key.toUpperCase().charCodeAt(0),
      text: type === 'keyDown' ? (key === 'Enter' ? '\r' : key.length === 1 ? key : undefined) : undefined,
    });
  }

  async function key(key, modifiers = 0, repeat = false) {
    await keyEvent('keyDown', key, modifiers, repeat);
    await keyEvent('keyUp', key, modifiers);
  }

  async function button(row, name) {
    const get = item => item.buttons.find(control => textIs(control, name));
    return get(await wait(row, item => get(item), `${name} button`));
  }

  async function press(row, name) {
    const control = await button(row, name);
    assert.ok(!control.disabled, `${context} ${row} ${name} is enabled`);
    await click(control);
  }

  async function choose(row, name) {
    const get = item => item.choices.find(control => textIs(control, name));
    const control = get(await wait(row, item => get(item), `${name} choice`));
    assert.ok(!control.disabled, `${context} ${row} ${name} is enabled`);
    await click(control);
  }

  async function selected(row, ...names) {
    const chosen = item => item.choices.filter(control => control.checked);
    await wait(row, item => chosen(item).length === names.length && names.every(name => chosen(item).some(choice => textIs(choice, name))),
      `selection [${names.join(', ')}]`);
  }

  async function step(row, title, current, total) {
    const numbered = item => item.progress && (
      (Number(item.progress.value) === current && Number(item.progress.max) === total) ||
      new RegExp(`\\b${current}\\b.*\\b${total}\\b`, 'u').test(item.progress.text));
    return wait(row, item => item.title === title && (current === undefined || numbered(item)),
      `step ${title}${current === undefined ? '' : ` (${current}/${total})`}`);
  }

  async function toast(title, ...detail) {
    const notices = () => read(`Array.from(document.querySelectorAll(${JSON.stringify(notifications)}))
      .filter(el=>el.getClientRects().length).map(el=>({
        text:el.innerText || el.textContent,
        dismiss:Array.from(el.querySelectorAll('button')).find(button=>button.innerText.trim()==='Dismiss')
          ?.getBoundingClientRect().toJSON(),
      }))`);
    const match = list => list?.find(entry => normalize(entry.text).includes(title) &&
      detail.every(value => normalize(entry.text).includes(value)));
    const notice = match(await until(notices, match, `submission toast ${title} with ${detail.join(', ')}`));
    // Close the verified notification through its real button so stacked toasts cannot cover later fixtures.
    if (notice.dismiss?.width > 0) {
      const {x, y} = await read('({x:scrollX,y:scrollY})');
      await click({...notice.dismiss, name: 'Dismiss notification'});
      await until(notices, list => !match(list), `dismisses the verified ${title} notification`);
      // Dismissing a focused toast can return focus to an offscreen control.
      await read(`scrollTo(${x},${y});new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))`);
    }
  }

  async function fieldValue(row, field) {
    if (!gpu) return (await state(row)).inputs.find(item => item.id === field.id)?.value;
    return canvas(`(() => {
      const control=JSON.parse(m.debug_example_controls()).find(item=>item.id===${JSON.stringify(field.id)});
      return control && JSON.parse(m.debug_example_elements())
        .find(item=>item.kind==='input' && item.x===control.x && item.y===control.y)?.text;
    })()`);
  }

  async function fill(row, answer, prefix = '') {
    const snapshot = await wait(row, item => item.inputs.length === 1, 'has one visible custom answer input');
    const [field] = snapshot.inputs;
    assert.equal(await fieldValue(row, field), prefix, `${context} ${row} initial input text`);
    await click(field);
    await wait(row, item => item.inputs[0]?.focused, 'focusing the actual editor');
    if (prefix) await key('End');
    if (gpu) {
      for (const character of answer) await key(character);
    } else {
      await cdp.send('Input.insertText', {text: answer});
    }
    await until(() => fieldValue(row, field), value => value === prefix + answer, `${row} editor accepts ${answer}`);
  }

  async function mode(value, label) {
    const locate = () => gpu ? canvas(`(() => {
      const item=JSON.parse(m.debug_example_controls()).find(item=>item.example==='shortcuts' && item.kind==='select');
      if (!item) return null;
      const origin=document.querySelector('canvas').getBoundingClientRect();
      const rect=r=>({...r,x:r.x+origin.x,y:r.y+origin.y});
      return {...rect(item),rows:item.rows?.map(rect)};
    })()`) : read(`(() => {
      const root=document.querySelector(${JSON.stringify(selector('shortcuts'))});
      const select=root?.querySelector('select');
      return select&&{...select.getBoundingClientRect().toJSON(),value:select.value};
    })()`);
    const style = await until(locate, item => item?.width > 0, 'shortcut style selector');
    if (gpu) {
      await click(style);
      const menu = await until(locate, item => item?.open && item.rows?.some(row => row.label === label), `shortcut style ${label}`);
      await click(menu.rows.find(row => row.label === label));
    } else {
      await read(`document.querySelector(${JSON.stringify(selector('shortcuts') + ' select')}).focus()`);
      await key(label[0].toLowerCase());
      if (value === 'none') await key('o');
    }
    await until(locate, item => item?.value === value, `shortcut mode ${value}`);
  }

  async function demo() {
    const row = 'demo';
    const first = 'What should the agent build next?';
    await step(row, first, 1, 3);
    await press(row, 'Next');
    await wait(row, item => item.title === first && item.error === 'Choose an answer to continue.',
      'blank required step reports the authored error');
    await choose(row, 'Approval checkpoints');
    await selected(row, 'Approval checkpoints');
    await key('Enter', 2, true);
    assert.equal((await state(row)).title, first, 'Held Ctrl+Enter does not navigate');
    await key('Enter', 2);
    await step(row, 'What should every progress update include?', 2, 3);
    await choose(row, 'Progress');
    await choose(row, 'Risks');
    await selected(row, 'Progress', 'Risks');
    await press(row, 'Previous');
    await step(row, first, 1, 3);
    await selected(row, 'Approval checkpoints');
    await press(row, 'Next');
    await selected(row, 'Progress', 'Risks');
    await press(row, 'Next');
    await step(row, 'When should work begin?', 3, 3);
    await choose(row, 'Next development cycle');
    await press(row, 'Save plan');
    await toast('Agent plan saved', 'Direction: approvals', 'Progress signals: progress, risks', 'Timing: next-cycle');
  }

  async function multiple() {
    const row = 'multiple';
    await step(row, 'What context should the agent inspect?');
    await choose(row, 'Relevant source files');
    await key('Tab');
    await wait(row, item => item.choices.some(control => textIs(control, 'Existing tests') && control.focused), 'Tab reaches the next checkbox');
    await key(' ');
    await selected(row, 'Relevant source files', 'Existing tests');
    await choose(row, 'Architecture documentation');
    await choose(row, 'Relevant source files');
    await selected(row, 'Existing tests', 'Architecture documentation');

    const source = 'Relevant source files';
    await keyEvent('keyDown', 'a');
    await selected(row, source, 'Existing tests', 'Architecture documentation');
    for (let repeat = 0; repeat < 3; repeat++) {
      await keyEvent('keyDown', 'a', 0, true);
      const choices = (await state(row)).choices.filter(control => control.checked);
      const expected = [source, 'Existing tests', 'Architecture documentation'];
      assert.ok(choices.length === expected.length && expected.every(name => choices.some(choice => textIs(choice, name))),
        `${context} repeated A leaves the initial selection intact: ${choices.map(choice => choice.name).join(', ')}`);
    }
    await keyEvent('keyUp', 'a');

    await choose(row, source);
    await choose(row, 'Existing tests');
    await choose(row, 'Recent commit history');
    await key('Tab');
    await wait(row, item => item.buttons.some(control => textIs(control, 'Share context') && control.focused),
      'Tab from the final checkbox reaches Share context');
    await key('b');
    await wait(row, item => item.choices.some(control => textIs(control, 'Existing tests') && control.checked && control.focused),
      'B from Share context selects and focuses Existing tests');
    await choose(row, 'Recent commit history');
    await selected(row, 'Existing tests', 'Architecture documentation');
    await press(row, 'Share context');
    await toast('Context selected', 'Context: tests, docs');
  }

  async function freeform() {
    const row = 'freeform';
    await step(row, 'How should the agent approach this refactor?');
    await choose(row, 'Make the smallest safe change');
    await selected(row, 'Make the smallest safe change');
    await fill(row, 'stage changes');
    await selected(row);
    assert.ok(await button(row, 'Use this approach'));
    await key('Enter', 4);
    await toast('Approach selected', 'Approach: stage changes');
  }

  async function skip() {
    const row = 'skip';
    await step(row, 'What kind of change is this?', 1, 3);
    await choose(row, 'Bug fix');
    await press(row, 'Next');
    await step(row, 'Are there any implementation constraints?', 2, 3);
    await press(row, 'Skip');
    await step(row, 'How should the work be reviewed?', 3, 3);
    await choose(row, 'Tests and diff review');
    await press(row, 'Submit brief');
    await toast('Agent brief submitted', 'Task: fix', 'Constraints: Skipped', 'Review: both');
  }

  async function shortcuts() {
    const row = 'shortcuts';
    await step(row, 'What should the agent do next?');
    await wait(row, item => item.shortcuts.join('').toLowerCase() === 'abc', 'shows letter key hints');
    await choose(row, 'Inspect the implementation');
    await key('b');
    await selected(row, 'Run the relevant tests');
    await mode('numbers', 'Numbers');
    await wait(row, item => item.shortcuts.join('') === '123', 'changes to number key hints');
    await choose(row, 'Inspect the implementation');
    await key('3');
    await selected(row, 'Prepare the patch');
    await mode('none', 'No shortcuts');
    await wait(row, item => item.shortcuts.length === 0, 'hides key hints when disabled');
    await choose(row, 'Prepare the patch');
    await key('1');
    await selected(row, 'Prepare the patch');
    await press(row, 'Confirm action');
    await toast('Next action selected', 'Action: patch', 'Shortcuts: none');
  }

  async function validation() {
    const row = 'validation';
    const first = 'How much detail should the answer include?';
    await step(row, first, 1, 2);
    await choose(row, 'Concise summary');
    await press(row, 'Next');
    await step(row, 'Who will read the answer?', 2, 2);
    await choose(row, 'Public audience');
    await press(row, 'Validate answers');
    await wait(row, item => item.title === first && item.error === 'Public answers need enough context. Choose a complete answer.',
      'cross-answer validation sends focus back to the invalid step');
    await choose(row, 'Complete answer');
    await wait(row, item => !item.error, 'correcting the choice clears the validation error');
    await press(row, 'Next');
    await selected(row, 'Public audience');
    await press(row, 'Validate answers');
    await toast('Agent response configured', 'Detail: complete', 'Audience: public');
  }

  async function controlled() {
    const row = 'controlled';
    await step(row, 'What may the agent change?', 1, 3);
    await wait(row, item => item.status === 'Current checkpoint: Change scope', 'reflects the host checkpoint');
    await choose(row, 'Component and related tests');
    await press(row, 'Next');
    await step(row, 'Which verification level should it use?', 2, 3);
    await wait(row, item => item.status === 'Current checkpoint: Verification', 'host checkpoint advances');
    await choose(row, 'Targeted tests');
    await press(row, 'Next');
    await step(row, 'What should the agent return when finished?', 3, 3);
    await wait(row, item => item.status === 'Current checkpoint: Final output', 'host checkpoint reaches output');
    await choose(row, 'Concise summary');
    await press(row, 'Save workflow');
    await toast('Agent workflow configured', 'Scope: tests', 'Verification: targeted', 'Output: summary');
  }

  async function resume() {
    const row = 'resume';
    const saved = 'How should the migration be verified?';
    await step(row, saved, 2, 3);
    await selected(row, 'Run migration tests', 'Run the typecheck');
    await press(row, 'Previous');
    await step(row, 'What kind of migration is this?', 1, 3);
    await selected(row, 'Incremental migration');
    await choose(row, 'Single cutover');
    await press(row, 'Next');
    await choose(row, 'Perform a manual smoke test');
    await press(row, 'Next');
    await step(row, 'Anything else the agent should remember?', 3, 3);
    await key('Tab');
    await wait(row, item => item.inputs[0]?.focused, 'Tab from the newly active Notes group reaches its saved editor');
    await fill(row, ' revised', 'Keep the existing public API stable.');
    await press(row, 'Reset changes');
    await toast('Saved answers restored');
    await step(row, saved, 2, 3);
    await selected(row, 'Run migration tests', 'Run the typecheck');
    await press(row, 'Next');
    const notes = await step(row, 'Anything else the agent should remember?', 3, 3);
    assert.equal(await fieldValue(row, notes.inputs[0]), 'Keep the existing public API stable.', `${context} reset restores saved note`);
    await press(row, 'Update draft');
    await toast('Draft updated', 'Migration: incremental', 'Verification: tests, typecheck', 'Notes: Keep the existing public API stable.');
  }

  async function conditional() {
    const row = 'conditional';
    const runtime = 'Where should the agent run?';
    const approval = 'When should the agent request approval?';
    await step(row, runtime, 1, 2);
    await selected(row, 'Local workspace');
    await press(row, 'Next');
    await step(row, approval, 2, 2);
    await press(row, 'Previous');
    await choose(row, 'Cloud workspace');
    await step(row, runtime, 1, 3);
    await press(row, 'Next');
    await step(row, 'Which cloud environment should it use?', 2, 3);
    await choose(row, 'Staging');
    await press(row, 'Next');
    await step(row, approval, 3, 3);
    await choose(row, 'Before writing files');
    await press(row, 'Save execution plan');
    await toast('Execution plan saved', 'Runtime: cloud', 'Environment: staging', 'Approval: writes');
    await press(row, 'Previous');
    await press(row, 'Previous');
    await choose(row, 'Local workspace');
    await press(row, 'Next');
    await step(row, approval, 2, 2);
    await press(row, 'Save execution plan');
    await toast('Execution plan saved', 'Runtime: local', 'Environment: Not applicable', 'Approval: writes');
  }

  async function navigationState() {
    const row = 'navigation-state';
    const first = 'What may the agent modify?';
    await step(row, first, 1, 2);
    const next = await button(row, 'Next');
    assert.ok(next.disabled, `${context} Next is disabled until Permission is answered`);
    await click(next);
    await step(row, first, 1, 2);
    await choose(row, 'Project files');
    await press(row, 'Next');
    await step(row, 'What must pass before completion?', 2, 2);
    assert.ok((await button(row, 'Save permissions')).disabled, `${context} submit is disabled until Verification is answered`);
    await choose(row, 'Tests and types');
    await press(row, 'Save permissions');
    await toast('Permissions saved', 'Permission: files', 'Verification: types');
  }

  async function progress() {
    const row = 'progress';
    const questions = [
      ['How large is the change?', 'Small patch'], ['How should commits be organized?', 'Logical commits'],
      ['Which tests should run?', 'Targeted tests'], ['How should the work be delivered?', 'Patch only'],
    ];
    for (const [index, [title, answer]] of questions.entries()) {
      const progress = await step(row, title, index + 1, questions.length);
      assert.equal(progress.progress.text, `Checkpoint ${index + 1} of 4`, `${context} custom segmented progress text`);
      await choose(row, answer);
      if (index < questions.length - 1) await press(row, 'Next');
    }
    await press(row, 'Finish plan');
    await toast('Pull request plan ready', 'Scope: small', 'Commits: logical', 'Tests: targeted', 'Delivery: patch');
  }

  function isAnimating(motion) {
    return motion?.running || (motion?.opacity ?? 1) < 0.99 || Math.abs(motion?.translateY ?? 0) > 0.1;
  }

  async function setMotionPreference(reduced) {
    await cdp.send('Emulation.setEmulatedMedia', {
      features: [{name: 'prefers-reduced-motion', value: reduced ? 'reduce' : 'no-preference'}],
    });
    await until(() => read("matchMedia('(prefers-reduced-motion: reduce)').matches"), value => value === reduced,
      `live media preference is ${reduced ? 'reduce' : 'no-preference'}`);
    await read('new Promise(done=>requestAnimationFrame(done))');
  }

  // Sample the projected item on the actual pointer release. Reading it
  // only after another CDP round trip can miss an entire short transition.
  async function navigateAnimated(action, title, index) {
    if (gpu) {
      await canvas(`(() => {
        window.firstItemFrame = undefined;
        document.querySelector('canvas').addEventListener('pointerup', () => {
          const parts = JSON.parse(m.debug_example_controls()).filter(item =>
            item.example === 'animated' && item.width > 0 && item.height > 0);
          window.firstItemFrame = {
            title: parts.find(item => item.slot === 'questionnaire-title')?.text,
            motion: parts.find(item => item.slot === 'questionnaire-item'),
          };
        }, {once: true});
      })()`);
    }
    await press('animated', action);
    const item = await step('animated', title, index, 3);
    if (!gpu) return item;
    const frame = await read('window.firstItemFrame');
    assert.equal(frame?.title, title, context + ' first frame belongs to the new question');
    assert.ok(frame.motion, context + ' first frame includes motion diagnostics');
    return {...item, motion: frame.motion};
  }

  async function animated() {
    const row = 'animated';
    await step(row, 'What should the agent do?', 1, 3);
    await choose(row, 'Implement the requested change');
    const review = await navigateAnimated('Next', 'How should the work be reviewed?', 2);
    const settled = item => item.motion?.opacity >= 0.99 && !isAnimating(item.motion);
    if (scenario === 'reduced-motion') {
      // The pinned data-active animation overrides its reduced-motion utility.
      if (host === 'reference') {
        await wait(row, settled, 'pinned item settles at full opacity');
        return;
      }
      const noMotion = item => assert.ok(settled(item),
        `${context} item appears at full opacity without movement: ${JSON.stringify(item.motion)}`);
      noMotion(review);
      await setMotionPreference(false);
      await choose(row, 'Targeted checks');
      const delivery = await navigateAnimated('Next', 'How should the result be delivered?', 3);
      assert.ok(isAnimating(delivery.motion), `${context} live no-preference enables transitions`);
      await wait(row, settled, 'live transition settles');
      await setMotionPreference(true);
      noMotion(await navigateAnimated('Previous', 'How should the work be reviewed?', 2));
      return;
    }
    assert.ok(isAnimating(review.motion), `${context} entering the next item animates`);
    await wait(row, settled, 'item settles at full opacity');
    await choose(row, 'Targeted checks');
    await press(row, 'Next');
    await step(row, 'How should the result be delivered?', 3, 3);
    await choose(row, 'Concise summary');
    await press(row, 'Save workflow');
    await toast('Agent workflow saved', 'Task: implement', 'Review: targeted', 'Delivery: summary');
  }

  async function card() {
    const row = 'card';
    await step(row, 'What should the agent work on?', 1, 2);
    await choose(row, 'Fix the failing tests');
    await key('2');
    await selected(row, 'Refactor the data layer');
    await press(row, 'Next');
    await step(row, 'What should the final handoff include?', 2, 2);
    await choose(row, 'Summary and changed files');
    await press(row, 'Create task');
    await toast('Agent task created', 'Task: refactor', 'Handoff: files');
  }

  async function dialog() {
    const row = 'dialog';
    const opener = 'Open clarification';
    const focusedControl = item => item.choices.some(control => control.focused) ||
      item.buttons.some(control => !textIs(control, opener) && control.focused);
    await press(row, opener);
    await step(row, 'Which files are in scope?', 1, 2);
    await wait(row, item => item.dialogFocus || focusedControl(item), 'keyboard focus enters the modal');
    await key('Tab');
    await wait(row, focusedControl, 'Tab reaches a control inside the modal');
    await key('Escape');
    await wait(row, item => !item.title && item.buttons.some(control => textIs(control, opener) && control.focused),
      'Escape dismisses the modal and restores trigger focus');
    await key('Enter');
    await step(row, 'Which files are in scope?', 1, 2);
    await choose(row, 'Component only');
    await key('Tab');
    await wait(row, item => item.buttons.some(control => textIs(control, 'Cancel') && control.focused),
      'Tab after a selected radio reaches Cancel');
    await key('ArrowRight');
    await step(row, 'How much verification is needed?', 2, 2);
    await press(row, 'Cancel');
    await wait(row, item => !item.title && item.buttons.some(control => textIs(control, opener) && control.focused),
      'Cancel also dismisses the modal and restores trigger focus');
    await press(row, opener);
    await step(row, 'Which files are in scope?', 1, 2);
    await selected(row);
    await choose(row, 'Component only');
    await press(row, 'Next');
    await step(row, 'How much verification is needed?', 2, 2);
    await choose(row, 'Targeted tests');
    await press(row, 'Send answer');
    await toast('Clarification sent', 'Scope: component', 'Verification: targeted');
    await wait(row, item => !item.title && item.buttons.some(control => textIs(control, opener)), 'submission closes the modal');
  }

  async function shortDialog() {
    const row = 'dialog';
    const findControl = (item, name) => [...item.choices, ...item.buttons].find(control => textIs(control, name));
    const visibleRegion = item => item.viewport ?? item.panel;
    const reachable = (item, name) => {
      const control = findControl(item, name);
      const clip = visibleRegion(item);
      if (!control || !clip) return false;
      const x = control.x + control.width / 2;
      const y = control.y + control.height / 2;
      return x >= Math.max(0, clip.x) && x < Math.min(width, clip.x + clip.width) &&
        y >= Math.max(0, clip.y) && y < Math.min(viewportHeight, clip.y + clip.height);
    };
    async function reveal(name, deltaY) {
      const snapshot = await state(row);
      if (reachable(snapshot, name)) return;
      const clip = visibleRegion(snapshot);
      assert.ok(clip?.width > 0 && clip.height > 0, `${context} has a visible modal scroll region`);
      const x = (Math.max(0, clip.x) + Math.min(width, clip.x + clip.width)) / 2;
      const y = (Math.max(0, clip.y) + Math.min(viewportHeight, clip.y + clip.height)) / 2;
      await cdp.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x, y, deltaX: 0, deltaY});
      await wait(row, item => reachable(item, name), `wheel reveals ${name} within the dialog viewport`);
    }

    await press(row, 'Open clarification');
    const initial = await step(row, 'Which files are in scope?', 1, 2);
    assert.ok(reachable(initial, 'Component only'), `${context} first choice is visible on open: ${JSON.stringify(initial.viewport)}`);
    await choose(row, 'Component only');
    await selected(row, 'Component only');
    if (host !== 'reference') {
      const before = await state(row);
      assert.ok(before.viewport && !reachable(before, 'Next'), `${context} Next begins below the modal viewport`);
    }
    if (gpu) {
      await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 1, y: 1});
      await key('PageDown');
      await wait(row, item => reachable(item, 'Next'), 'Page Down scrolls from the focused choice');
      await key('Home');
      await wait(row, item => reachable(item, 'Component only') && !reachable(item, 'Next'),
        'Home restores the first choice without relying on pointer hover');
    }
    await reveal('Next', 400);
    await press(row, 'Next');
    await step(row, 'How much verification is needed?', 2, 2);
    if (host !== 'reference') {
      await wait(row, item => reachable(item, 'Targeted tests'),
        'focus reveals the newly active question without another wheel gesture');
    } else {
      await reveal('Targeted tests', -400);
    }
    await choose(row, 'Targeted tests');
    await selected(row, 'Targeted tests');
    await reveal('Send answer', 400);
    await press(row, 'Send answer');
    await toast('Clarification sent', 'Scope: component', 'Verification: targeted');
    await wait(row, item => !item.title, 'submission closes the short dialog');
  }

  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: viewportHeight, deviceScaleFactor: 1, mobile: false});
  await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
  assert.equal(await read('document.documentElement.classList.contains("dark") || document.body.classList.contains("dark")'),
    theme === 'dark', `${context} ${theme} theme is active`);
  if (scenario === 'short-dialog') {
    await gotoRow('dialog');
    await shortDialog();
    return;
  }
  if (scenario === 'reduced-motion') {
    const previousOrigin = await read('performance.timeOrigin');
    await setMotionPreference(true);
    await cdp.send('Page.reload');
    await until(() => read(`performance.timeOrigin !== ${previousOrigin} && document.documentElement.dataset.smoke === 'pass' &&
      matchMedia('(prefers-reduced-motion: reduce)').matches`), Boolean, 'mounts with reduced motion enabled');
    await gotoRow('animated');
    await animated();
    return;
  }
  if (scenario === 'rtl') {
    assert.equal(await read('document.documentElement.dir'), 'rtl', `${context} RTL override active`);
    await gotoRow('demo');
    await step('demo', 'What should the agent build next?', 1, 3);
    await choose('demo', 'Tool call timeline');
    await press('demo', 'Next');
    await step('demo', 'What should every progress update include?', 2, 3);
    const previous = await button('demo', 'Previous');
    const next = await button('demo', 'Next');
    assert.ok(previous.x > next.x, `${context} Previous and Next mirror in RTL`);
    await click(previous);
    await step('demo', 'What should the agent build next?', 1, 3);
    await selected('demo', 'Tool call timeline');
    return;
  }
  const examples = {demo, multiple, freeform, skip, shortcuts, validation, controlled, resume, conditional,
    'navigation-state': navigationState, progress, animated, card, dialog};
  assert.deepEqual([...rows.keys()], Object.keys(examples));
  for (const [row, exercise] of Object.entries(examples)) {
    if (requestedRows.size && !requestedRows.has(row)) continue;
    await gotoRow(row);
    await exercise();
  }
}

try {
  const selected = process.argv.slice(2);
  for (const row of requestedRows) assert.ok(rows.has(row), `Unknown Questionnaire row ${row}`);
  assert.ok([0, 320, 840].includes(requestedWidth), `Unknown Questionnaire width ${requestedWidth}`);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const [width, theme] of [[840, 'light'], [320, 'dark']]) {
      if (requestedWidth && requestedWidth !== width) continue;
      const params = new URLSearchParams({component: 'questionnaire', theme});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, width, theme));
    }
    if (host !== 'reference' && (!requestedWidth || requestedWidth === 320) &&
      (!requestedRows.size || requestedRows.has('demo'))) {
      const params = new URLSearchParams({component: 'questionnaire', theme: 'dark', dir: 'rtl'});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, 320, 'dark', 'rtl'));
    }
    if (!requestedWidth || requestedWidth === 320) {
      const params = new URLSearchParams({component: 'questionnaire', theme: 'dark'});
      const url = `http://127.0.0.1:${port}/${path}?${params}`;
      for (const [row, scenario] of [['animated', 'reduced-motion'], ['dialog', 'short-dialog']]) {
        if (requestedRows.size && !requestedRows.has(row)) continue;
        await withPage(url, cdp => verify(cdp, host, 320, 'dark', scenario));
      }
    }
    console.log('Verified Questionnaire', host);
  }
} finally {
  closeServer();
}
