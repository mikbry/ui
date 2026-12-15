// Run through the normal showcase Chrome harness with --conversation.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';

// Exercise combinations absent from the sample with copies of the rendered slots.
function verticalActions() {
  const box = el => el.getBoundingClientRect();
  const edge = thread.dir === 'rtl' ? 'left' : 'right';
  const results = [];
  for (const media of [false, true]) {
    const file = parts('attachment')[1].cloneNode(true);
    const actions = parts('attachment-actions')[0].cloneNode(true);
    if (!media) file.querySelector('[data-slot=attachment-media]').remove();
    file.append(openFile.cloneNode(true), actions);
    thread.append(file);
    const content = file.querySelector('[data-slot=attachment-content]');
    for (const count of [1, 9]) {
      while (actions.children.length < count) actions.append(saveFile.cloneNode(true));
      const row = box(actions), body = box(content), outer = box(file);
      const inside = [...actions.children].every(button => {
        const rect = box(button);
        return rect.width > 0 && rect.height > 0 && rect.left >= outer.left &&
          rect.right <= outer.right && rect.top >= outer.top && rect.bottom <= outer.bottom;
      });
      const separate = media ? row.bottom <= body.top : row.top >= body.bottom;
      const inset = Math.abs(outer[edge] - row[edge]);
      results.push({ media, count, inside, separate, inset, height: row.height, metadata: body.height });
    }
    file.remove();
  }
  return results;
}

function nestedMessages() {
  const slot = (el, name) => el.querySelector('[data-slot=' + name + ']');
  const message = (align, ghost) => {
    const el = parts('message')[0].cloneNode(true);
    el.dataset.align = align;
    slot(el, 'attachment-group').remove();
    if (ghost) slot(el, 'bubble').dataset.variant = 'ghost';
    return el;
  };
  const styles = el => {
    const content = slot(el, 'message-content');
    const footer = content.querySelector(':scope > [data-slot=message-footer]');
    return [
      getComputedStyle(slot(el, 'bubble')).alignSelf.replace('flow-end', 'flex-end'),
      getComputedStyle(slot(el, 'message-header')).paddingInlineStart,
      footer && getComputedStyle(footer).paddingInlineStart,
      footer && getComputedStyle(footer).justifyContent.replace('flow-end', 'flex-end'),
      getComputedStyle(slot(el, 'message-avatar')).transform !== 'none',
    ];
  };
  const results = [];
  for (const outerEnd of [true, false]) {
    const outer = message(outerEnd ? 'end' : 'start', outerEnd);
    const inner = message(outerEnd ? 'start' : 'end', !outerEnd);
    slot(outer, 'message-content').append(inner);
    thread.append(outer);
    results.push(styles(outer), styles(inner));
    if (!outerEnd) {
      slot(outer, 'message-content').querySelector(':scope > [data-slot=message-footer]').remove();
      results.push(styles(outer));
    }
    outer.remove();
  }
  return results;
}

export async function checkConversation({ send, evaluate, origin, target }) {
  await send('Page.navigate', { url: origin });
  const deadline = Date.now() + 8000;
  while (!await evaluate('!!document.querySelector("[data-slot=message-group]")')) {
    assert(Date.now() < deadline, 'Conversation did not mount');
    await delay(50);
  }
  await evaluate(`
    window.thread = document.querySelector('[data-slot=message-group]');
    window.parts = slot => [...thread.querySelectorAll('[data-slot="' + slot + '"]')];
    window.openFile = parts('attachment-trigger')[0];
    window.saveFile = parts('attachment-action')[0];
    window.framework = document.querySelector('[role=combobox][aria-label="Project framework"]');
    window.eventsSeen = [];
    const log = console.log;
    console.log = (...args) => { eventsSeen.push(args[0]); log(...args); };
    thread.scrollIntoView({ block: 'center', behavior: 'instant' });
  `);
  assert.deepEqual(await evaluate("parts('bubble').map(el => el.dataset.variant)"),
    ['secondary', 'muted', 'default', 'tinted', 'ghost', 'outline', 'destructive']);
  assert.deepEqual(await evaluate("parts('attachment').map(el => el.dataset.state)"),
    ['done', 'processing', 'idle', 'uploading', 'error']);
  assert.deepEqual(await evaluate("parts('marker').map(el => el.dataset.variant)"),
    ['separator', 'border', 'default']);
  assert.deepEqual(await evaluate(`[parts('marker-icon')[0].ariaHidden,
    parts('attachment-action')[1].disabled, parts('attachment-media')[1].dataset.variant,
    parts('bubble-reactions')[1].dataset.side, getComputedStyle(parts('attachment')[2]).borderStyle]`),
  ['true', true, 'image', 'top', 'dashed']);
  const { nodes } = await send('Accessibility.getFullAXTree');
  const buttons = nodes.filter(n => n.role.value === 'button').map(n => n.name.value);
  const open = buttons.indexOf('Open Route.pdf');
  assert(open >= 0);
  assert.deepEqual(buttons.slice(open, open + 3), ['Open Route.pdf', 'Save', 'Retry']);

  for (const [width, dir] of [[1200, 'ltr'], [360, 'ltr'], [360, 'rtl']]) {
    await send('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false });
    await evaluate(`thread.dir = '${dir}';
      thread.scrollIntoView({ block: 'center', behavior: 'instant' });
      new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))`);
    const geometry = await evaluate(`(() => {
      const box = el => el.getBoundingClientRect();
      const rtl = thread.dir === 'rtl';
      const start = rtl ? 'right' : 'left', end = rtl ? 'left' : 'right';
      const last = parts('message')[1];
      const body = parts('message-content')[1];
      const primary = parts('bubble')[2];
      const avatar = box(parts('message-avatar')[1]);
      return [thread.scrollWidth <= thread.clientWidth + 1,
        rtl ? avatar.right <= box(body).left : avatar.left >= box(body).right,
        Math.abs(box(primary)[end] - box(body)[end]) < 1,
        parts('bubble-reactions').every(el => {
          const edge = el.dataset.align === 'start' ? start : end;
          const inset = Math.abs(box(el)[edge] - box(el.parentElement)[edge]);
          return Math.abs(inset - 12) < 1;
        }),
        parts('bubble').every(b => b.dataset.variant === 'ghost' ||
          box(b).width <= .8 * box(b.parentElement).width + 1),
        parts('bubble-content').every(el => el.scrollWidth <= el.clientWidth + 1),
        box(parts('attachment-title')[0]).width > 20,
        box(last).width > 100];
    })()`);
    assert(geometry.every(Boolean), JSON.stringify({ width, dir, geometry }));
    const rows = await evaluate(`(${verticalActions})()`);
    for (const row of rows) {
      assert(row.inside && row.separate && row.metadata > 0, JSON.stringify({ width, dir, row }));
      if (row.media) assert(Math.abs(row.inset - 13) < 1, JSON.stringify(row));
    }
    assert(rows[3].height > 104, 'wrapped actions exceed the square preview');
    console.log(width, dir, 'vertical actions', JSON.stringify(rows));
    const nested = await evaluate(`(${nestedMessages})()`);
    console.log(width, dir, 'nested messages', JSON.stringify(nested));
    assert.deepEqual(nested, [
      ['flex-end', '0px', '0px', 'flex-end', true],
      ['auto', '12px', '12px', 'normal', true],
      ['auto', '12px', '12px', 'normal', true],
      ['flex-end', '0px', '0px', 'flex-end', true],
      ['auto', '12px', null, null, false],
    ], JSON.stringify({ width, dir, nested }));
    assert(await evaluate(`(() => {
      const title = parts('attachment-title')[1];
      const original = title.textContent;
      title.textContent = original.repeat(20);
      const style = getComputedStyle(title);
      const clipped = title.clientWidth > 0 && title.scrollWidth > title.clientWidth
        && style.overflow === 'hidden' && style.textOverflow === 'ellipsis';
      title.textContent = original;
      return clipped;
    })()`), 'long vertical attachment title uses an ellipsis');
    const { data } = await send('Page.captureScreenshot', { format: 'png' });
    const suffix = dir === 'rtl' ? '-rtl' : '';
    await writeFile(`${target}/conversation-${width}${suffix}.png`, Buffer.from(data, 'base64'));
    // Clicking an attachment dismisses a draft without committing the highlighted result.
    await evaluate('framework.focus(); framework.select()');
    await send('Input.insertText', { text: 'Ye' });
    assert(await evaluate(`framework.getAttribute('aria-expanded') === 'true' &&
      document.getElementById(framework.getAttribute('aria-activedescendant')).textContent === 'Yew'`));
    await evaluate(`openFile.scrollIntoView({block:'center', inline:'nearest', behavior:'instant'});
      new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))`);
    for (const element of ["parts('attachment-title')[0]", 'saveFile']) {
      const point = await evaluate(`(() => {
        const {x, y, width, height} = ${element}.getBoundingClientRect();
        return { x: x + width/2, y: y + height/2 };
      })()`);
      if (element !== 'saveFile') {
        await send('Input.dispatchMouseEvent', { ...point, type: 'mouseMoved' });
        assert(await evaluate(`openFile.matches(':hover') && getComputedStyle(openFile).opacity === '0'`),
          'hovering the trigger leaves the file visible');
      }
      for (const type of ['mousePressed', 'mouseReleased']) {
        await send('Input.dispatchMouseEvent', { ...point, type, button: 'left', clickCount: 1 });
      }
      assert(await evaluate(`framework.getAttribute('aria-expanded') === 'false' &&
        framework.value === '' && !framework.hasAttribute('aria-activedescendant')`));
    }
    await evaluate('openFile.focus()');
    assert(await evaluate(`getComputedStyle(openFile.parentElement).boxShadow !== 'none'`),
      'the file shows focus on its transparent trigger');
    for (const [key, code] of [['Tab', 9], ['Enter', 13]]) {
      for (const type of ['keyDown', 'keyUp']) {
        const text = key === 'Enter' && type === 'keyDown' ? '\r' : '';
        await send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: code, text, unmodifiedText: text });
      }
    }
    assert(await evaluate('document.activeElement === saveFile'));
    assert.deepEqual(await evaluate('eventsSeen.splice(0)'), ['Opened Route.pdf', 'Saved Route.pdf', 'Saved Route.pdf']);
  }
  console.log('Conversation passed at 1200 and 360 CSS pixels, including RTL at 360');
}
