// A control that gets the focus in the browser canvas is brought into view,
// with its ring, through the canvas's scroll areas and the page's own scrollers,
// and so is the line of the caret while typing (#1430). Every key and click is
// the browser's own (DevTools `Input`).
import assert from 'node:assert/strict';
import { isDeepStrictEqual } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const WIDTH = 1000;
const HEIGHT = 800;
/** The keyboard ring, outside the control's box. */
const RING = 3;
const STARTUP = Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);
/** The canvas's controls, in Tab order: their name, and the element that holds the focus. */
const CONTROLS = ['Button: first', 'TextField: name', 'Button: link', 'slider', 'Select', 'ToggleButton: bold', 'TextField: picture', 'Button: last'];
const FIRST = CONTROLS[0];
const LAST = CONTROLS.at(-1);
/** The Tab order of `content=areas`. */
const AREAS = ['ScrollArea', 'Select', 'Button: one', 'Button: two', 'TextField: three', 'Button: four', 'ScrollArea', 'Button: west', 'Button: middle', 'Button: east'];
const CODES = { Tab: 9, Enter: 13, ' ': 32, Escape: 27, ArrowUp: 38, ArrowDown: 40, Backspace: 8, Home: 36, End: 35 };

/** `areas`: the canvas's scroll areas and a dialog. `caret`: typing. `motion`:
 * reduced motion. `ends`: the ends of the canvas, and panels. `layout`: the
 * parents and ancestors of the canvas. `presses`: presses that the canvas hands
 * on. Else: the focus. */
const part = process.argv[2];
const failures = [];
let passed = 0;

/** Reads in the document that has the canvas: the page's, or its frame's. */
function driver(cdp) {
  /** The screen's pixels for one of the canvas's, which a transform changes. */
  const unit = `const unit = canvas => {
    const shown = canvas.getBoundingClientRect().width, own = canvas.width / devicePixelRatio;
    return Math.abs(shown - own) < 1 ? 1 : shown / own;
  };`;
  const run = expression => evaluate(cdp, expression, { awaitPromise: true });
  const inner = body => run(`(() => {
    const win = document.getElementById('frame')?.contentWindow ?? window;
    const doc = win.document;
    return (${body})(win, doc);
  })()`);
  const frames = () => inner(`win => new Promise(done => win.requestAnimationFrame(() => win.requestAnimationFrame(() => done(true))))`);
  /** The name of what has the focus, in one word for each control. */
  const focused = () => inner(`(win, doc) => {
    const active = doc.activeElement;
    if (active?.id === 'before' || active?.id === 'after') return active.id;
    if (active === doc.body || !win.mikui) return '';
    if (active.hasAttribute('data-mikui-canvas-slider')) return 'slider';
    return win.mikui.debug_focused_control();
  }`);
  const settles = async (read, expected, message, within = 5000) => {
    const deadline = Date.now() + within;
    let found = await read();
    while (!isDeepStrictEqual(found, expected) && Date.now() < deadline) {
      await delay(20);
      found = await read();
    }
    assert.deepEqual(found, expected, message);
  };
  /** What has the focus, or the line of its caret, is out of view in a scroll
   * area, in `scroller` or behind the header: how far. */
  const hidden = (margin = 0, caret = false, ringed = RING) => inner(`(win, doc) => {
    ${unit}
    const active = doc.activeElement;
    const canvas = doc.getElementById('mikui-canvas');
    let box;
    if (active.id === 'before' || active.id === 'after') {
      const r = active.getBoundingClientRect();
      box = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    } else {
      let found = win.mikui.debug_focused_rect(), ring = ${ringed};
      if (!found.length) return 'no focused control';
      if (${caret} && active.tagName === 'TEXTAREA') {
        // No line wraps here, and the field shows all of its rows.
        const [x, y, , , line] = win.mikui.debug_focused_text();
        const row = active.value.slice(0, active.selectionStart).split('\\n').length - 1;
        found = [x, y + row * line, 2, line];
        ring = 0;
      }
      const k = unit(canvas);
      const [x, y, width, height] = found.map(value => value * k);
      ring *= k;
      const c = canvas.getBoundingClientRect();
      box = { left: c.left + x - ring, top: c.top + y - ring, right: c.left + x + width + ring, bottom: c.top + y + height + ring };
    }
    const out = [];
    const inside = (name, clip) => {
      for (const [side, by] of Object.entries({ left: clip.left - box.left, top: clip.top - box.top, right: box.right - clip.right, bottom: box.bottom - clip.bottom })) {
        if (by > 0.5) out.push(name + ' ' + side + ' by ' + Math.round(by));
      }
    };
    if (active.id !== 'before' && active.id !== 'after') {
      const c = canvas.getBoundingClientRect();
      const areas = [...win.mikui.debug_focused_clips()];
      for (let i = 0; i < areas.length; i += 4) {
        const [x, y, width, height] = areas.slice(i, i + 4).map(value => value * unit(canvas));
        inside('area ' + i / 4, { left: c.left + x, top: c.top + y, right: c.left + x + width, bottom: c.top + y + height });
      }
    }
    for (let node = canvas, view = win; view; ) {
      for (let at = node.parentElement; at && at !== view.document.body && at !== view.document.documentElement; at = at.parentElement) {
        if (!/auto|scroll/.test(view.getComputedStyle(at).overflowY)) continue;
        const r = at.getBoundingClientRect();
        inside(at.id, { left: r.left + at.clientLeft, top: r.top + at.clientTop, right: r.left + at.clientLeft + at.clientWidth, bottom: r.top + at.clientTop + at.clientHeight });
      }
      const root = view.document.documentElement;
      const header = view.document.getElementById('header');
      inside(view === window ? 'window' : 'frame', {
        left: ${margin} ? -1e9 : 0, top: header ? header.getBoundingClientRect().bottom : ${margin},
        right: ${margin} ? 1e9 : root.clientWidth, bottom: root.clientHeight - ${margin},
      });
      const frame = view.frameElement;
      if (!frame) break;
      const r = frame.getBoundingClientRect();
      box = { left: box.left + r.left + frame.clientLeft, top: box.top + r.top + frame.clientTop, right: box.right + r.left + frame.clientLeft, bottom: box.bottom + r.top + frame.clientTop };
      node = frame;
      view = view.parent;
    }
    return out.join(', ');
  }`);
  /** The canvas's place and size in what scrolls, whatever the scroll. */
  const stands = () => inner(`(win, doc) => {
    const canvas = doc.getElementById('mikui-canvas');
    const c = canvas.getBoundingClientRect(), scroller = doc.getElementById('scroller');
    const from = scroller ? scroller.getBoundingClientRect().top - scroller.scrollTop : -win.scrollY;
    return [Math.round(c.left + win.scrollX + (scroller?.scrollLeft ?? 0)), Math.round(c.top - from), Math.round(c.width), Math.round(c.height)];
  }`);
  /** Every scroll position there is. */
  const scrolls = () => inner(`(win, doc) => [scrollX, scrollY, win.scrollX, win.scrollY, doc.getElementById('scroller')?.scrollTop ?? 0, ...[...(win.mikui?.debug_scroll_offsets() ?? [])].filter(Boolean)].map(Math.round)`);
  const press = async (key, shift = false, control = false) => {
    const letter = key.length === 1 && !control ? key : undefined;
    for (const type of [key === 'Tab' ? 'rawKeyDown' : 'keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key,
        windowsVirtualKeyCode: CODES[key] ?? key.toUpperCase().charCodeAt(0), modifiers: (shift ? 8 : 0) | (control ? 2 : 0),
        text: type === 'keyDown' ? (key === 'Enter' ? '\r' : letter) : undefined,
      });
    }
  };
  /** A key that moves the focus to `name`. */
  const to = async (name, key = 'Tab', shift = false) => {
    await press(key, shift);
    await settles(focused, name, `${shift ? 'Shift+' : ''}${key} to ${name}`);
    await frames();
  };
  const inView = async (margin) => assert.equal(await hidden(margin), '', `${await focused()} is in view`);
  const caretInView = async (after) => assert.equal(await hidden(0, true), '', `the caret is in view after ${after}`);
  /** A key that edits or moves the caret, after which its line shows. */
  const type = async (key, control = false) => {
    await press(key, false, control);
    await frames();
    await caretInView(key);
  };
  /** Focus on `name`, by Tab from `id`. */
  const reach = async (names, id = 'before') => {
    await start(id);
    for (const name of names) await to(name, 'Tab', id === 'after');
  };
  /** A real turn of the wheel over a point of the canvas. */
  const wheel = async (x, y, deltaY) => {
    const before = await scrolls();
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', ...await at(x, y), deltaX: 0, deltaY });
    await settles(async () => isDeepStrictEqual(before, await scrolls()), false, `the wheel turns ${deltaY}`);
    // The browser scrolls over several frames.
    let last = await scrolls();
    for (let same = 0; same < 3; ) {
      await frames();
      const next = await scrolls();
      same = isDeepStrictEqual(last, next) ? same + 1 : 0;
      last = next;
    }
  };
  /** The box of a control from the canvas's top, read while it has the focus. */
  const boxes = new Map();
  /** Puts the canvas's `y` at `at` under the top of its nearest scroller, by scrolling that. */
  const place = async (y, at) => {
    await inner(`(win, doc) => {
      ${unit}
      const canvas = doc.getElementById('mikui-canvas');
      const scroller = doc.getElementById('scroller');
      const off = () => canvas.getBoundingClientRect().top - (scroller?.getBoundingClientRect().top ?? 0) + ${y} * unit(canvas) - ${at};
      if (scroller) {
        window.scrollTo({ top: 600 - 100, behavior: 'instant' });
        scroller.scrollBy({ top: off(), behavior: 'instant' });
      } else if (win !== window) {
        window.scrollTo({ top: 600 - 100, behavior: 'instant' });
        win.scrollBy({ top: off(), behavior: 'instant' });
      } else window.scrollBy({ top: off(), behavior: 'instant' });
    }`);
    await frames();
  };
  /** The window that shows the canvas, as the canvas's own `y` positions. */
  const height = () => inner(`(win, doc) => doc.getElementById('scroller')?.clientHeight ?? win.innerHeight`);
  /** A point of the canvas, in the window. */
  const at = (x, y) => inner(`(win, doc) => {
    ${unit}
    const canvas = doc.getElementById('mikui-canvas');
    const c = canvas.getBoundingClientRect(), k = unit(canvas);
    const f = win.frameElement?.getBoundingClientRect() ?? { left: 0, top: 0 };
    return { x: f.left + c.left + ${x} * k, y: f.top + c.top + ${y} * k };
  }`);
  /** A real click at a point of the canvas. */
  const click = async (x, y) => {
    const point = await at(x, y);
    for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 });
    }
    await frames();
  };
  const load = async query => {
    const origin = await run('performance.timeOrigin');
    await cdp.send('Page.navigate', { url: `http://127.0.0.1:${port}/canvas-focus.html?${query}` });
    await settles(() => run(`performance.timeOrigin !== ${origin} && document.documentElement.dataset.smoke || ''`).catch(() => ''), 'pass', query, STARTUP);
    await frames();
  };
  /** Focus on `before` or `after`, in view, without the browser's own scroll. */
  const start = async id => {
    await inner(`(win, doc) => {
      const element = doc.getElementById('${id}');
      element.scrollIntoView({ block: 'center', behavior: 'instant' });
      element.focus({ preventScroll: true });
    }`);
    await frames();
    await settles(focused, id, `focus on ${id}`);
  };
  /** Tab through the canvas once, to record each control's box. */
  const measure = async () => {
    if (boxes.size) return;
    await load('shape=page');
    await start('before');
    for (const name of CONTROLS) {
      await to(name);
      const [x, y, width, height_] = await inner(`win => [...win.mikui.debug_focused_rect()]`);
      boxes.set(name, { x, y, width, height: height_ });
    }
  };
  const rect = () => inner(`win => [...win.mikui.debug_focused_rect()]`);
  return { cdp, run, inner, frames, focused, settles, hidden, stands, scrolls, press, to, inView, caretInView, type, reach, wheel, at, rect, boxes, place, height, click, load, start, measure };
}

async function check(label, run) {
  try {
    await run();
    passed += 1;
    console.log(`ok ${label}`);
  } catch (error) {
    failures.push(`${label}: ${error.message.split('\n').slice(0, 6).join(' ')}`);
    console.log(`FAIL ${failures.at(-1)}`);
  }
}

/** Tab from before the canvas through it and out, and back. */
async function traversal(page, label, query, controls = CONTROLS) {
  for (const [way, ends, names] of [['forwards', ['before', 'after'], controls], ['backwards', ['after', 'before'], [...controls].reverse()]]) {
    await check(`${label} Tab ${way}`, async () => {
      await page.load(query);
      await page.start(ends[0]);
      const hidden = [];
      const stands = await page.stands();
      for (const name of [...names, ends[1]]) {
        await page.to(name, 'Tab', way === 'backwards');
        const found = await page.hidden();
        if (found) hidden.push(`${name}: ${found}`);
        assert.deepEqual(await page.stands(), stands, `the canvas stays in its place at ${name}`);
      }
      assert.deepEqual(hidden, [], 'out of view');
    });
  }
}

/** A parent that shares out its room, and a scaled ancestor or canvas. */
async function layout(page, label, shape) {
  for (const [what, query] of [
    ['last in a flex column with space between', 'parent=between'],
    ['in a centred flex column with a gap', 'parent=centred'],
    ['last in a flex column with space between, unanchored', 'parent=between&unanchored=1'],
    ['in a centred flex column with a gap, unanchored', 'parent=centred&unanchored=1'],
    ['last in a grid with space between, unanchored', 'parent=grid&unanchored=1'],
    ['at half size', 'scale=0.5'],
    ['at one and a half times its size', 'scale=1.5'],
    ['itself scaled by one and a half', 'own=1.5'],
    ['itself scaled by four fifths', 'own=0.8'],
    ['itself scaled by one and a half in a box at half size', 'scale=0.5&own=1.5'],
  ]) {
    await traversal(page, `${label} canvas ${what},`, `${shape}&${query}`);
    if (!query.startsWith('parent=')) continue;
    await check(`${label} canvas ${what}, a control in view moves nothing`, async () => {
      await page.load(`${shape}&${query}`);
      await page.start('before');
      await page.to(FIRST);
      // The window shows the first two controls together.
      await page.place(0, 10);
      const recorded = await record(page);
      await page.to(CONTROLS[1]);
      await page.to(FIRST, 'Tab', true);
      await rest(page);
      const seen = values(await recorded());
      assert.ok(seen.every(axis => axis.length === 1), `moved: ${JSON.stringify(seen)}`);
      await page.inView();
    });
  }
}

/** Nothing moves when the control is in view already. */
async function still(page, label, query) {
  const unmoved = async act => {
    const before = await page.scrolls();
    await act();
    await page.inView();
    assert.deepEqual(await page.scrolls(), before, 'no scroll position changes');
  };
  await check(`${label} a control in view moves nothing`, async () => {
    await page.measure();
    await page.load(query);
    await page.start('before');
    await page.to(FIRST);
    // The window shows the first two controls together.
    await page.place(0, 10);
    await unmoved(() => page.to(CONTROLS[1]));
    await unmoved(() => page.to(FIRST, 'Tab', true));
  });
  await check(`${label} entering with the canvas's top out of view`, async () => {
    await page.load(query);
    await page.start('before');
    await page.place(0, -15);
    await unmoved(() => page.to(FIRST));
  });
  await check(`${label} entering backwards with the canvas's bottom out of view`, async () => {
    await page.load(query);
    await page.measure();
    const last = page.boxes.get(LAST);
    await page.load(query);
    await page.start('after');
    const bottom = await page.inner(`(win, doc) => doc.getElementById('mikui-canvas').offsetHeight`);
    await page.place(bottom, await page.height() + 15);
    assert.ok(bottom - (last.y + last.height + RING) > 15, `the last control is in view: ${bottom} ${JSON.stringify(last)}`);
    await unmoved(() => page.to(LAST, 'Tab', true));
  });
}

/** A press never moves the page. */
async function clicks(page, label, query) {
  await check(`${label} a press on a control half out of view moves nothing`, async () => {
    await page.measure();
    const moved = [];
    for (const name of ['Button: first', 'TextField: name', 'Button: link', 'slider', 'Select', 'ToggleButton: bold', 'TextField: picture', 'Button: last']) {
      const box = page.boxes.get(name);
      await page.load(query);
      await page.place(box.y + box.height / 2, await page.height());
      const before = await page.scrolls();
      await page.click(box.x + box.width / 2, box.y + box.height / 4);
      // The focus the press gives, where it gives one, comes with these frames.
      await page.frames();
      const after = await page.scrolls();
      if (!isDeepStrictEqual(before, after)) moved.push(`${name}: ${before} -> ${after}`);
    }
    assert.deepEqual(moved, [], 'moved');
  });
  await check(`${label} a right or middle press that gives the canvas the focus moves nothing`, async () => {
    for (const [button, buttons] of [['right', 2], ['middle', 4]]) {
      await page.load(query);
      await page.start('before');
      // The first control, which gets the focus, is above the window.
      await page.place(600, 0);
      const before = await page.scrolls();
      const point = await page.at(700, 700);
      for (const type of ['mousePressed', 'mouseReleased']) {
        await page.cdp.send('Input.dispatchMouseEvent', { type, ...point, button, buttons: type === 'mousePressed' ? buttons : 0, clickCount: 1 });
      }
      await page.frames();
      await page.settles(() => page.focused(), FIRST, `the ${button} press gives the focus`);
      assert.deepEqual(await page.scrolls(), before, `after the ${button} press`);
      // And the next Tab brings its control into view as ever.
      await page.to(CONTROLS[1]);
      await page.inView();
    }
  });
  await check(`${label} presses that open and close a Select move nothing`, async () => {
    await page.load(query);
    await page.measure();
    const box = page.boxes.get('Select');
    await page.load(query);
    await page.place(box.y + box.height / 2, await page.height());
    const before = await page.scrolls();
    await page.click(box.x + box.width / 2, box.y + box.height / 4);
    await page.settles(() => page.focused(), 'option: Apple', 'the press opens the list');
    assert.deepEqual(await page.scrolls(), before, 'after the press that opens');
    await page.click(box.x + box.width + 200, box.y - 40);
    await page.settles(() => page.focused(), 'Select', 'the press closes the list');
    assert.deepEqual(await page.scrolls(), before, 'after the press that closes');
  });
}

/** The canvas hands the focus on to a native element of its first control. */
async function firsts(page, label, shape) {
  for (const [kind, name] of [['link', 'Button: link'], ['slider', 'slider'], ['file', 'TextField: picture'], ['field', 'TextField: name']]) {
    await check(`${label} a right or middle press on a canvas whose first control is a ${kind} moves nothing`, async () => {
      for (const [button, buttons] of [['right', 2], ['middle', 4]]) {
        await page.load(`${shape}&content=first-${kind}`);
        await page.start('before');
        await page.place(600, 0);
        const before = await page.scrolls();
        const point = await page.at(700, 700);
        const recorded = await record(page);
        for (const type of ['mousePressed', 'mouseReleased']) {
          await page.cdp.send('Input.dispatchMouseEvent', { type, ...point, button, buttons: type === 'mousePressed' ? buttons : 0, clickCount: 1 });
        }
        await page.frames();
        await page.settles(() => page.focused(), name, `the ${button} press gives the focus`);
        await rest(page);
        const seen = values(await recorded());
        assert.ok(seen.every(axis => axis.length === 1), `the ${button} press moved: ${JSON.stringify(seen)}`);
        assert.deepEqual(await page.scrolls(), before, `after the ${button} press`);
        // And the next Tab brings its control into view as ever.
        await page.to('Button: last');
        await page.inView();
      }
    });
  }
}

/** What a press on a canvas whose first control is a link leaves behind holds
 * no later focus back. */
async function after(page, label, shape) {
  const given = [
    ['a Tab', async () => page.to('Button: link')],
    ['canvas.focus()', async () => page.inner(`(win, doc) => doc.getElementById('mikui-canvas').focus()`)],
    ['focus() on the link', async () => page.inner(`(win, doc) => doc.querySelector('[data-mikui-canvas-link]').focus()`)],
  ];
  const press = async (type, x, y) => page.cdp.send('Input.dispatchMouseEvent', { type, ...await page.at(x, y), button: 'right', buttons: type === 'mousePressed' ? 2 : 0, clickCount: 1 });
  for (const cancelled of [false, true]) {
    for (const [how, give] of given) {
      // A cancelled press gives the canvas no focus of its own.
      if (cancelled && how === 'a Tab') continue;
      const what = cancelled ? 'a right press that the page cancelled' : 'a right press let go off the canvas';
      await check(`${label} ${how} still shows the first link after ${what}`, async () => {
        await page.load(`${shape}&content=first-link`);
        await page.start('before');
        await page.place(600, 0);
        if (cancelled) await page.inner(`(win, doc) => doc.getElementById('mikui-canvas').addEventListener('mousedown', event => event.preventDefault())`);
        await press('mousePressed', 700, 700);
        await page.frames();
        // Let go left of the canvas.
        await press('mouseReleased', -5, 700);
        await page.frames();
        await page.start('before');
        await page.place(600, 0);
        await give();
        await page.settles(() => page.focused(), 'Button: link', how);
        await rest(page);
        await page.inView();
      });
    }
  }
}

/** A card that a press opens gives its first control, a link, the focus. */
async function cards(page, label, shape) {
  const query = `${shape}&content=card&margin=1`;
  /** The margin that the canvas asks for, and how far inside it the link starts. */
  const MARGIN = 40, SHORT = 16;
  let trigger, link;
  const learn = async () => {
    if (link) return;
    await page.load(query);
    await page.start('before');
    await page.to('Button: who');
    trigger = await page.rect();
    // With room under it: the card does not turn over.
    await page.place(trigger[1], 100);
    await page.click(trigger[0] + trigger[2] / 2, trigger[1] + trigger[3] / 2);
    await page.settles(() => page.focused(), 'Button: inside', 'the press opens the card');
    link = await page.rect();
    assert.ok(link[1] > trigger[1], `the card is under its trigger: ${link} ${trigger}`);
  };
  /** From the link's lower side to that of what scrolls it. */
  const room = () => page.inner(`(win, doc) => {
    const scroller = doc.getElementById('scroller');
    const end = scroller ? scroller.getBoundingClientRect().top + scroller.clientTop + scroller.clientHeight : doc.documentElement.clientHeight;
    return end - doc.getElementById('mikui-canvas').getBoundingClientRect().top - ${link[1] + link[3]};
  }`);
  /** The link is to stand in the window, but in the margin. */
  const low = async () => {
    await page.place(link[1] + link[3], await page.height() - MARGIN + SHORT);
    await rest(page);
    const found = await room();
    assert.ok(found > RING && found < MARGIN, `the link is to stand in the margin: ${found}`);
    return found;
  };
  const mouse = async type => page.cdp.send('Input.dispatchMouseEvent', {
    type, ...await page.at(trigger[0] + trigger[2] / 2, trigger[1] + trigger[3] / 2), button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1,
  });
  /** A press on the trigger and its release, each seen over several frames. */
  const unmoved = async () => {
    for (const type of ['mousePressed', 'mouseReleased']) {
      const recorded = await record(page);
      await mouse(type);
      await rest(page);
      const seen = values(await recorded());
      assert.ok(seen.every(axis => axis.length === 1), `${type} moved: ${JSON.stringify(seen)}, the link had ${await room()} under it`);
    }
  };
  const opens = async () => {
    await mouse('mouseMoved');
    await unmoved();
    await page.settles(() => page.focused(), 'Button: inside', 'the press opens the card');
    assert.deepEqual(await page.rect(), link, 'the card is on the same side');
  };
  await check(`${label} a press that opens a card with a link moves nothing`, async () => {
    await learn();
    await page.load(query);
    await page.start('before');
    await low();
    await opens();
  });
  await check(`${label} a second press on the card's trigger moves nothing`, async () => {
    await learn();
    await page.load(query);
    await page.start('before');
    await low();
    await opens();
    await unmoved();
    // It closes the card.
    await page.settles(() => page.focused(), 'Button: who', 'the focus goes back to the trigger');
    assert.equal(await page.inner(`(win, doc) => doc.querySelectorAll('[data-mikui-canvas-link]').length`), 0, 'the card is closed');
  });
  await check(`${label} a key that opens the card brings its link out of the margin`, async () => {
    await learn();
    await page.load(query);
    await page.start('before');
    await page.to('Button: who');
    const before = await low();
    await page.press('Enter');
    await page.settles(() => page.focused(), 'Button: inside', 'the key opens the card');
    await rest(page);
    const found = await room();
    assert.ok(found >= MARGIN - 0.5, `the link has ${found} under it, ${before} before the key`);
  });
}

/** Focus that no key of the canvas and no press gave. */
async function given(page, label, query) {
  const away = async name => {
    const box = page.boxes.get(name);
    // Well under the window: the control is out of view.
    await page.place(box.y - 500, -500 + 20);
    await page.place(box.y, await page.height() + 300);
  };
  await check(`${label} canvas.focus() by the program`, async () => {
    await page.measure();
    await page.load(query);
    // The canvas is in the window, its first control above it.
    await page.place(200, 0);
    await page.inner(`(win, doc) => doc.getElementById('mikui-canvas').focus()`);
    await page.settles(() => page.focused(), FIRST, 'the first control');
    await page.frames();
    await page.inView();
  });
  for (const [name, selector] of [['TextField: name', '[data-mikui-canvas-text-input][aria-label="name"]'], ['Button: link', '[data-mikui-canvas-link]'], ['slider', '[data-mikui-canvas-slider]']]) {
    await check(`${label} focus() on the native element of ${name}, as an assistive technology gives it`, async () => {
      await page.load(query);
      await page.measure();
      await page.load(query);
      await away(name);
      await page.inner(`(win, doc) => doc.querySelector('${selector}').focus()`);
      await page.settles(() => page.focused(), name, 'focus');
      await page.frames();
      await page.inView();
    });
  }
}

/** Arrows that move the focus. */
async function arrows(page, label, query) {
  await check(`${label} an arrow in a toggle group`, async () => {
    await page.load(query);
    await page.start('before');
    for (const name of CONTROLS.slice(0, 6)) await page.to(name);
    const box = await page.inner(`win => [...win.mikui.debug_focused_rect()]`);
    // The next item is under the window.
    await page.place(box[1] + box[3] + 10, await page.height());
    await page.to('ToggleButton: italic', 'ArrowDown');
    await page.inView();
    await page.place(box[1] + 36 * 2, 0);
    await page.to('ToggleButton: bold', 'ArrowUp');
    await page.inView();
  });
  await check(`${label} arrows in the list of a Select`, async () => {
    await page.load(query);
    await page.start('before');
    for (const name of CONTROLS.slice(0, 5)) await page.to(name);
    await page.to('option: Apple', 'Enter');
    for (const [key, name] of [['ArrowDown', 'option: Banana'], ['ArrowDown', 'option: Blueberry']]) {
      await page.to(name, key);
      await page.inView();
    }
    // The page scrolls on, until the rows above are out of the window. Further
    // than its trigger, and the list would close.
    const [, y] = await page.inner(`win => [...win.mikui.debug_focused_rect()]`);
    await page.place(y - 10, 0);
    for (const name of ['option: Banana', 'option: Apple']) {
      await page.to(name, 'ArrowUp');
      await page.inView();
    }
  });
}

/** A header over the page, and a margin that the canvas asks for. */
async function margins(page) {
  await traversal(page, 'sticky header', 'shape=page&sticky=1');
  await check('scroll-margin on the canvas', async () => {
    await page.load('shape=page&margin=1');
    await page.start('after');
    for (const name of [...CONTROLS].reverse()) {
      const before = await page.scrolls();
      await page.to(name, 'Tab', true);
      // A control in view already stays where it is.
      if (!isDeepStrictEqual(before, await page.scrolls())) await page.inView(40);
      else await page.inView();
    }
  });
}

/** Controls in canvas scroll areas. */
async function areas(page, label, shape) {
  const query = `${shape}&content=areas`;
  await traversal(page, `${label} scroll areas`, query, AREAS);
  // The first area is half under the window, then half over it.
  for (const [way, id, first, names] of [
    ['under', 'before', [], AREAS.slice(0, 6)],
    ['over', 'after', AREAS.slice(6).reverse(), AREAS.slice(0, 6).reverse()],
  ]) {
    await check(`${label} a scroll area half ${way} the window`, async () => {
      await page.load(query);
      await page.reach(first, id);
      const hidden = [];
      for (const [index, name] of names.entries()) {
        await page.to(name, 'Tab', id === 'after');
        // Before each control of the area, the page is back where it cuts it.
        const found = await page.hidden();
        if (found) hidden.push(`${name}: ${found}`);
        if (index < names.length - 1) await page.place(70, id === 'before' ? await page.height() : 0);
      }
      assert.deepEqual(hidden, [], 'out of view');
    });
  }
  await check(`${label} presses that open and close a Select whose ring is cut off move nothing`, async () => {
    await page.load(query);
    await page.reach(AREAS.slice(0, 2));
    const [x, y, width, height] = await page.rect();
    await page.wheel(x + width / 2, y + height / 2, 6);
    const [, top] = await page.rect();
    const [, clip] = await page.inner(`win => [...win.mikui.debug_focused_clips()]`);
    assert.ok(top >= clip && top - clip < RING, `the box is in view, its ring is not: ${top} ${clip}`);
    const before = await page.scrolls();
    // The open list is a scroll area of its own, after the page's.
    const unmoved = async message => assert.deepEqual((await page.scrolls()).slice(0, before.length), before, message);
    const click = () => page.click(x + width / 2, top + height / 4);
    for (let time = 0; time < 2; time += 1) {
      await click();
      await page.settles(async () => (await page.focused()).startsWith('option: '), true, 'the press opens the list');
      await unmoved('after the press that opens');
      await (time ? page.click(x + width + 200, y) : click());
      await page.settles(() => page.focused(), 'Select', 'the press closes the list');
      await unmoved('after the press that closes');
    }
  });
}

/** Tab in a modal dialog, which follows the window. */
async function dialog(page, label, shape) {
  await check(`${label} Tab in a modal dialog moves nothing`, async () => {
    await page.load(`${shape}&content=dialog`);
    await page.reach(['Alert Dialog: ask']);
    await page.to('Button: Cancel', 'Enter');
    await page.place(200, 0);
    const before = await page.scrolls();
    for (const [name, shift] of [['Button: Continue', false], ['Button: Cancel', false], ['Button: Continue', true], ['Button: Cancel', true]]) {
      await page.to(name, 'Tab', shift);
      assert.deepEqual(await page.scrolls(), before, `at ${name}`);
    }
  });
}

/** Where every scroller was, one entry for each time one of them moved. */
async function watched(page, act) {
  await page.inner(`(win, doc) => {
    const read = () => window.moves.push([scrollY, win.scrollY, doc.getElementById('scroller')?.scrollTop ?? 0]);
    // Where they start, too: one move too far and back counts.
    window.moves = [];
    read();
    for (const target of new Set([window, win, doc.getElementById('scroller') ?? win])) target.addEventListener('scroll', read);
    window.unwatch = () => { for (const target of new Set([window, win, doc.getElementById('scroller') ?? win])) target.removeEventListener('scroll', read); };
  }`);
  await act();
  await page.frames();
  await page.frames();
  const moves = await page.run('window.moves');
  await page.inner(`() => window.unwatch()`);
  // No position goes there and back.
  for (let axis = 0; axis < 3; axis += 1) {
    const steps = moves.slice(1).map((move, index) => Math.sign(move[axis] - moves[index][axis])).filter(Boolean);
    assert.ok(new Set(steps).size <= 1, `goes there and back: ${JSON.stringify(moves)}`);
  }
}

/** The caret's line while typing. */
async function typing(page, label, shape) {
  const query = `${shape}&content=editor`;
  /** Focus on the tall textarea, its top `under` pixels over the window's end. */
  const notes = async (under = 100) => {
    await page.load(query);
    await page.reach(['Button: end', 'Textarea: empty'], 'after');
    const [x, y, width, height] = await page.rect();
    assert.ok(height > await page.height(), `taller than the window: ${height}`);
    await page.place(y + under, await page.height());
    return [x, y, width];
  };
  /** The wheel turned over the canvas beside the fields, until the caret is out of view. */
  const away = async (deltaY = -500) => {
    const height = await page.height();
    const top = await page.inner(`(win, doc) => doc.getElementById('mikui-canvas').getBoundingClientRect().top - (doc.getElementById('scroller')?.getBoundingClientRect().top ?? 0)`);
    await page.wheel(700, height / 2 - top, deltaY);
    assert.notEqual(await page.hidden(0, true), '', 'the caret is out of view');
  };
  await check(`${label} Enter and letters down a tall textarea, and ArrowUp back`, async () => {
    await notes();
    for (let line = 0; line < 30; line += 1) {
      await page.type('Enter');
      if (line % 6 === 0) await page.type('a');
    }
    await page.type('Home');
    await page.type('End');
    for (let line = 0; line < 30; line += 1) await page.type('ArrowUp');
  });
  await check(`${label} typing after the mouse moved, and text without a key`, async () => {
    const [x, y] = await notes();
    await page.type('a');
    await away();
    await page.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...await page.at(x + 600, y) });
    await page.type('b');
    for (const [what, text] of [['text', 'word'], ['lines of text', '\n'.repeat(25) + 'end']]) {
      await away();
      await watched(page, () => page.cdp.send('Input.insertText', { text }));
      await page.caretInView(what);
    }
  });
  await check(`${label} a composition brings the caret into view`, async () => {
    await notes();
    await page.type('Enter');
    await away();
    await watched(page, () => page.cdp.send('Input.imeSetComposition', { text: 'kan', selectionStart: 3, selectionEnd: 3 }));
    await page.caretInView('a composing update');
    await away();
    await watched(page, () => page.cdp.send('Input.insertText', { text: 'kanji' }));
    await page.caretInView('the commit');
  });
  await check(`${label} Backspace and paste bring the caret back`, async () => {
    await notes();
    for (const key of ['a', 'Enter', 'b']) await page.type(key);
    await away();
    await page.type('Backspace');
    await away();
    await page.run(`navigator.clipboard.writeText('pasted')`);
    await page.press('v', false, true);
    await page.settles(() => page.inner(`(win, doc) => doc.activeElement.value.endsWith('pasted')`), true, 'pasted');
    await page.frames();
    await page.caretInView('paste');
  });
  await check(`${label} a write into a field without the focus moves nothing`, async () => {
    await notes();
    await page.type('a');
    await away();
    const before = await page.scrolls();
    await page.inner(`(win, doc) => {
      const other = doc.querySelector('[data-mikui-canvas-text-input][aria-label="single"]');
      other.value = 'filled';
      other.dispatchEvent(new win.InputEvent('input', { bubbles: true, inputType: 'insertReplacementText' }));
    }`);
    await page.frames();
    assert.deepEqual(await page.scrolls(), before, 'no scroll position changes');
  });
  await check(`${label} the end of a composition that sends no input brings the caret back`, async () => {
    await notes();
    await page.type('Enter');
    await page.cdp.send('Input.imeSetComposition', { text: 'kan', selectionStart: 3, selectionEnd: 3 });
    await page.frames();
    await away();
    await page.inner(`(win, doc) => doc.activeElement.dispatchEvent(new win.CompositionEvent('compositionend', { bubbles: true, data: 'kan' }))`);
    await page.frames();
    await page.caretInView('the end of the composition');
  });
  await check(`${label} a page scrolled away stays until the next key`, async () => {
    await notes();
    await page.type('a');
    await away();
    const before = await page.scrolls();
    const visible = () => page.inner(`win => win.mikui.debug_caret_visible()`);
    for (const shows of [false, true, false, true]) await page.settles(visible, shows, 'the caret blinks');
    await page.frames();
    assert.deepEqual(await page.scrolls(), before, 'the page has not moved');
    await page.type('b');
  });
  await check(`${label} letters in a field in view move nothing`, async () => {
    await page.load(query);
    await page.reach(['TextField: single']);
    const before = await page.scrolls();
    for (const key of ['a', 'b', 'c', 'Backspace']) await page.type(key);
    assert.deepEqual(await page.scrolls(), before, 'no scroll position changes');
  });
  await check(`${label} a field wholly clipped by its scroll area comes back when typed in`, async () => {
    await page.load(query);
    await page.reach(['TextField: single', 'ScrollArea', 'Button: in', 'TextField: deep']);
    const [x, y] = await page.rect();
    await page.type('a');
    await page.wheel(x + 10, y + 10, -500);
    assert.notEqual(await page.hidden(0, true), '', 'the field is out of view');
    await page.type('b');
  });
  await check(`${label} Enter in a textarea that its scroll area cuts`, async () => {
    await page.load(query);
    await page.reach(['TextField: single', 'ScrollArea', 'Button: in', 'TextField: deep', 'ScrollArea', 'Textarea: empty']);
    // The area starts half under the window.
    const [, y] = await page.rect();
    await page.place(y + 60, await page.height());
    for (let line = 0; line < 12; line += 1) await page.type('Enter');
    for (let line = 0; line < 12; line += 1) await page.type('ArrowUp');
  });
}

/** Records every scroll position: at the start, at each scroll, and as each
 * element gets the focus, where the browser's own scroll has happened. */
async function record(page) {
  await page.inner(`(win, doc) => {
    const scroller = () => doc.getElementById('scroller');
    const read = () => window.moves.push([scrollY, win.scrollY, scroller()?.scrollTop ?? 0].map(Math.round));
    window.moves = [];
    read();
    const targets = [...new Set([window, win, scroller() ?? win])];
    for (const target of targets) target.addEventListener('scroll', read);
    doc.addEventListener('focus', read, true);
    window.unwatch = () => {
      for (const target of targets) target.removeEventListener('scroll', read);
      doc.removeEventListener('focus', read, true);
    };
  }`);
  return async () => {
    const moves = await page.run('window.moves');
    await page.inner(`() => window.unwatch()`);
    return moves;
  };
}

/** Waits until no scroll position changes any more. */
async function rest(page) {
  let last = await page.scrolls();
  for (let same = 0; same < 4; ) {
    await delay(40);
    await page.frames();
    const next = await page.scrolls();
    same = isDeepStrictEqual(last, next) ? same + 1 : 0;
    last = next;
  }
}

/** The positions of each scroller, without repeats. */
const values = moves => [0, 1, 2].map(axis => [...new Set(moves.map(move => move[axis]))]);

async function reducedMotion(page, label, shape) {
  const query = `${shape}&smooth=1`;
  const system = value => page.cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value }] });
  const flag = value => page.inner(`win => win.mikui.set_focus_capture_reduced_motion(${value})`);
  /** `after` has the focus, and the last control is far from what shows. */
  const far = async () => {
    await page.inner(`(win, doc) => {
      if (doc.getElementById('scroller')) window.scrollTo({ top: 500, behavior: 'instant' });
      doc.getElementById('after').focus({ preventScroll: true });
    }`);
    await page.frames();
  };
  /** A key after which no scroller is seen on the way. */
  const jumps = async (act, message) => {
    const recorded = await record(page);
    await act();
    await page.frames();
    const first = await page.scrolls();
    await rest(page);
    const moves = await recorded();
    assert.deepEqual(await page.scrolls(), first, `${message}: final at the first frame`);
    const seen = values(moves);
    assert.ok(seen.some(axis => axis.length === 2), `${message}: the page moves: ${JSON.stringify(seen)}`);
    assert.ok(seen.every(axis => axis.length <= 2), `${message}: seen on the way: ${JSON.stringify(seen)}`);
  };
  const glides = async (act, message) => {
    const recorded = await record(page);
    await act();
    await rest(page);
    const seen = values(await recorded());
    assert.ok(seen.some(axis => axis.length > 2), `${message}: no position on the way: ${JSON.stringify(seen)}`);
  };
  for (const [name, on, off] of [
    // The flag is off again: the library asks the system itself.
    ['the system', async () => { await system('reduce'); await page.frames(); await flag(false); }, () => system('')],
    ['set_reduced_motion', () => flag(true), () => flag(false)],
  ]) {
    await check(`${label} reduced motion of ${name}: a focus and the caret jump`, async () => {
      await page.load(query);
      try {
        await far();
        // Changed while the page is open.
        await on();
        await jumps(() => page.to(LAST, 'Tab', true), 'focus');
        await page.inView();
        await page.load(`${query}&content=editor`);
        await on();
        await page.reach(['Button: end', 'Textarea: empty'], 'after');
        for (let line = 0; line < 3; line += 1) await page.press('Enter');
        await page.inner(`() => window.scrollBy({ top: 600, behavior: 'instant' })`);
        await page.inner(`(win, doc) => doc.getElementById('scroller')?.scrollBy({ top: 600, behavior: 'instant' })`);
        await page.frames();
        assert.notEqual(await page.hidden(0, true), '', 'the caret is out of view');
        await jumps(() => page.press('a'), 'caret');
        await page.caretInView('a letter');
      } finally {
        await off();
      }
    });
  }
  await check(`${label} without the preference, the page's own smooth scrolling`, async () => {
    await page.load(query);
    await far();
    await glides(() => page.to(LAST, 'Tab', true), 'focus');
    await page.inView();
  });
  // Lower than the distance between two controls.
  const low = height => page.cdp.send('Emulation.setDeviceMetricsOverride', { width: WIDTH, height, deviceScaleFactor: 1, mobile: false });
  /** A key, and the glide it starts is on its way. */
  const starts = async act => {
    const before = await page.scrolls();
    await act();
    await page.settles(async () => isDeepStrictEqual(before, await page.scrolls()), false, 'the glide starts');
  };
  await check(`${label} a second Tab while the page glides`, async () => {
    await low(300);
    try {
      await page.load(query);
      await far();
      const names = [...CONTROLS].reverse();
      for (const name of names.slice(0, 2)) {
        await page.to(name, 'Tab', true);
        await rest(page);
      }
      // On, and at once back to a control that still shows.
      await starts(() => page.press('Tab', true));
      await page.to(names[1]);
      await rest(page);
      await page.inView();
      // On twice.
      await page.to(names[2], 'Tab', true);
      await page.to(names[3], 'Tab', true);
      await rest(page);
      await page.inView();
    } finally {
      await low(HEIGHT);
    }
  });
  await check(`${label} typing while the page glides`, async () => {
    await low(300);
    try {
      await page.load(`${query}&content=editor`);
      await page.reach(['Button: end', 'Textarea: empty'], 'after');
      for (let line = 0; line < 30; line += 1) await page.press('Enter');
      await rest(page);
      // The page over the caret's line.
      await page.inner(`(win, doc) => (doc.getElementById('scroller') ?? window).scrollBy({ top: -500, behavior: 'instant' })`);
      await page.frames();
      await starts(() => page.press('a'));
      for (let line = 0; line < 20; line += 1) await page.press('ArrowUp');
      await rest(page);
      await page.caretInView('ArrowUp during the glide');
    } finally {
      await low(HEIGHT);
    }
  });
}

/** A frame taller than the window, and a box that `position: fixed` is relative to. */
async function ends(page, label, shape, topOut, bottomOut) {
  const query = `${shape}&content=ends`;
  /** The top of the frame, or of the box around the canvas, `top` under the top of what shows. */
  const put = top => page.inner(`(win, doc) => {
    const scroller = doc.getElementById('scroller');
    const jump = (target, y) => target.scrollTo({ top: y, behavior: 'instant' });
    if (scroller) { jump(window, 500); jump(scroller, ${-top}); }
    else jump(window, (win === window ? 1000 : 600) - ${top});
  }`);
  /** How far the focused control's ring is from the two edges of what shows. */
  const edges = () => page.inner(`(win, doc) => {
    const [, y, , height] = win.mikui.debug_focused_rect();
    const top = doc.getElementById('mikui-canvas').getBoundingClientRect().top + (win.frameElement?.getBoundingClientRect().top ?? 0) + y;
    const view = doc.getElementById('scroller')?.getBoundingClientRect() ?? { top: 0, bottom: document.documentElement.clientHeight };
    return { above: Math.round(top - ${RING} - view.top), below: Math.round(view.bottom - top - height - ${RING}) };
  }`);
  for (const [out, top, still, moved] of [['top', topOut, ['after', 'Button: bottom'], ['before', 'Button: top']], ['bottom', bottomOut, ['before', 'Button: top'], ['after', 'Button: bottom']]]) {
    for (const [from, name, moves] of [[...still, false], [...moved, true]]) {
      const shift = from === 'after';
      await check(`${label} ${out} out of view, ${shift ? 'Shift+' : ''}Tab to ${name} ${moves ? 'goes straight there' : 'moves nothing'}`, async () => {
        await page.load(query);
        await page.inner(`(win, doc) => doc.getElementById('${from}').focus({ preventScroll: true })`);
        await put(top);
        await page.frames();
        await page.settles(() => page.focused(), from, 'the start');
        const recorded = await record(page);
        await page.to(name, 'Tab', shift);
        await rest(page);
        const seen = values(await recorded());
        if (!moves) {
          assert.ok(seen.every(axis => axis.length === 1), `moved: ${JSON.stringify(seen)}`);
          await page.inView();
          return;
        }
        await page.inView();
        assert.ok(seen.every(axis => axis.length <= 2), `a detour: ${JSON.stringify(seen)}`);
        const found = await edges();
        // As little as shows it: at the edge it came over.
        const near = name === 'Button: top' ? found.above : found.below;
        assert.ok(Math.abs(near) <= 1, `further than needed: ${JSON.stringify(found)} ${JSON.stringify(seen)}`);
      });
    }
  }
}

/** The sentinels are in the top layer, and a page's own style for that layer
 * paints nothing behind them. */
async function sentinels(page) {
  await check('the focus sentinels are in the top layer, with no backdrop', async () => {
    await page.load('shape=page&transform=1');
    const found = await page.inner(`(win, doc) => {
      doc.head.insertAdjacentHTML('beforeend', '<style>::backdrop { background: red; }</style>');
      return [...doc.querySelectorAll('[data-mikui-focus-sentinel]')].map(sentinel =>
        [sentinel.matches(':popover-open'), win.getComputedStyle(sentinel, '::backdrop').display]);
    }`);
    assert.deepEqual(found, [[true, 'none'], [true, 'none']]);
  });
}

/** A scroll of the program right after its focus is the last word. */
async function theirs(page, label, shape) {
  await check(`${label} a page that the program scrolls after focus() stays there`, async () => {
    await page.load(shape);
    await page.place(200, 0);
    const there = await page.inner(`(win, doc) => {
      const scroller = doc.getElementById('scroller') ?? win;
      doc.getElementById('mikui-canvas').focus();
      scroller.scrollBy({ top: 700, behavior: 'instant' });
      return [win.scrollY, scroller.scrollTop ?? 0];
    }`);
    // Past the frames in which the focus is brought into view.
    for (let frames = 0; frames < 3; frames += 1) await page.frames();
    assert.deepEqual(await page.inner(`(win, doc) => [win.scrollY, doc.getElementById('scroller')?.scrollTop ?? 0]`), there);
  });
}

/** Tab out of an open Select closes it, which gives the trigger the focus on
 * the way. Only where the Tab ends counts. */
async function leaves(page, label, shape) {
  // Shift+Tab from an open list stops at its trigger, which is then shown.
  for (const [way, content, shift, to, edge, then] of [
    ['Tab to the next control', 'select', false, 'Button: below', 'upper', 'moves nothing'],
    ['Shift+Tab to the trigger', 'select', true, 'Select', 'lower', 'shows it without a detour'],
    ['Tab out of the canvas', 'select-last', false, 'after', 'upper', 'moves nothing'],
  ]) {
    await check(`${label} ${way}, from an open Select cut at the ${edge} edge, ${then}`, async () => {
      await page.load(`${shape}&content=${content}`);
      await page.start('before');
      for (const name of ['Button: above', 'Select']) await page.to(name);
      const [, y, , height] = await page.rect();
      await page.to('option: Apple', 'Enter');
      await page.place(edge === 'upper' ? y + 10 : y + height - 10, edge === 'upper' ? 0 : await page.height());
      assert.equal(await page.focused(), 'option: Apple', 'the list is open');
      const recorded = await record(page);
      await page.to(to, 'Tab', shift);
      await rest(page);
      const seen = values(await recorded());
      assert.ok(seen.every(axis => axis.length <= (to === 'Select' ? 2 : 1)), `moved: ${JSON.stringify(seen)}`);
      if (to !== 'after') await page.inView();
    });
  }
}

/** Panels that move the focus. Their lists follow the window, so a row that the
 * keys are on stays in view also after the page scrolled away from it. */
async function panels(page, label, shape) {
  /** Focus on the trigger of `content`, by Tab. */
  const trigger = async (content, name) => {
    await page.load(`${shape}&content=${content}`);
    await page.reach([name]);
    return page.rect();
  };
  await check(`${label} arrows in the calendar, over the edge of a month`, async () => {
    await page.load(`${shape}&content=calendar`);
    await page.start('before');
    // The buttons of the header, then the grid's one stop.
    let name = '';
    for (let stop = 0; stop < 4 && !name.includes('14'); stop += 1) {
      await page.press('Tab');
      await page.frames();
      name = await page.focused();
    }
    assert.match(name, /14/, 'the day has the focus');
    for (const [key, day] of [['ArrowDown', /01-21/], ['ArrowDown', /01-28/], ['ArrowDown', /02-04/], ['ArrowDown', /02-11/], ['ArrowUp', /02-04/], ['ArrowUp', /01-28/]]) {
      const [x, y, width, height] = await page.rect();
      // The row that the key goes to is out of view.
      await page.place(key === 'ArrowDown' ? y + height + RING : y - RING, key === 'ArrowDown' ? await page.height() : 0);
      await page.press(key);
      await page.frames();
      const now = await page.focused();
      assert.match(now, day, `${key} to ${day}: ${now}`);
      await page.inView();
    }
  });
  for (const [content, name, open, row] of [['menu', 'Button: actions', 'Enter', /Billing|Settings/], ['combobox', 'Combobox', 'Enter', /option/]]) {
    await check(`${label} arrows in the list of the ${content}`, async () => {
      await page.load(`${shape}&content=${content}`);
      await page.start('before');
      await page.press('Tab');
      await page.frames();
      const found = [await page.focused()];
      await page.press(open);
      await page.frames();
      // A row of a menu has a fill and no ring; a row of the Combobox is not
      // the focus, which stays in the query.
      const shows = async () => {
        if (content === 'menu') assert.equal(await page.hidden(0, false, 0), '', `${await page.focused()} is in view`);
        else await highlighted();
      };
      const highlighted = async () => {
        const off = await page.inner(`(win, doc) => {
          const [box] = JSON.parse(win.mikui.debug_comboboxes());
          const title = ['Apple', 'Banana', 'Blueberry', 'Grapes', 'Pineapple'][box.active];
          const row = box.rows.find(row => row.title === title)?.bounds;
          if (!row) return title + ' has no row';
          const canvas = doc.getElementById('mikui-canvas').getBoundingClientRect();
          const view = doc.getElementById('scroller')?.getBoundingClientRect();
          const top = canvas.top + row.y, bottom = top + row.height;
          const over = Math.max(0, view?.top ?? 0) - top, under = bottom - Math.min(view?.bottom ?? 1e9, document.documentElement.clientHeight);
          return over > 0.5 || under > 0.5 ? title + ' out by ' + Math.round(Math.max(over, under)) : '';
        }`);
        assert.equal(off, '', 'the highlighted row is in view');
      };
      /** The top of the row that the keys are on. */
      const rowTop = async () => content === 'menu' ? (await page.rect())[1] : page.inner(`win => {
        const [box] = JSON.parse(win.mikui.debug_comboboxes());
        const title = ['Apple', 'Banana', 'Blueberry', 'Grapes', 'Pineapple'][box.active];
        return box.rows.find(row => row.title === title).bounds.y;
      }`);
      for (let step = 0; step < 4; step += 1) {
        await page.press('ArrowDown');
        await page.frames();
        found.push(await page.focused());
        await shows();
      }
      // The page scrolls on, until the rows above are out of the window.
      await page.place(await rowTop() - 10, 0);
      found.push(await page.focused());
      for (let step = 0; step < 4; step += 1) {
        await page.press('ArrowUp');
        await page.frames();
        found.push(await page.focused());
        await shows();
      }
      console.log(`  ${content}: ${found.join(' | ')}`);
    });
  }
  await check(`${label} a menu that opens as Space is released`, async () => {
    const [, y] = await trigger('menu', 'Button: actions');
    const key = type => page.cdp.send('Input.dispatchKeyEvent', { type, key: ' ', code: 'Space', windowsVirtualKeyCode: 32, text: type === 'keyDown' ? ' ' : undefined });
    await key('keyDown');
    // While the key is down, the page takes the trigger to the lower edge: in the
    // scrolling div, the menu that then opens under it is cut off.
    await page.place(y + 36 + RING, await page.height());
    assert.equal(await page.focused(), 'Button: actions', 'the menu is not open yet');
    await key('keyUp');
    await page.settles(async () => (await page.focused()).startsWith('menuitem: '), true, 'the focus is in the menu');
    await page.frames();
    assert.equal(await page.hidden(0, false, 0), '', `${await page.focused()} is in view`);
  });
  await check(`${label} arrows on a link in a navigation menu`, async () => {
    await trigger('links', 'button: things');
    await page.press('Enter');
    await page.frames();
    for (const name of ['link: two', 'link: three']) await page.to(name, 'ArrowDown');
    const [, y] = await page.rect();
    // The page takes the link to the upper edge. The panel follows the window,
    // so the link before it shows too, and stays so.
    await page.place(y - 10, 0);
    await page.to('link: two', 'ArrowUp');
    await page.inView();
  });
}

try {
  await withPage(`http://127.0.0.1:${port}/canvas-focus.html?shape=page`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1, mobile: false });
    // A press on the file field asks for a file: nothing opens.
    await cdp.send('Page.enable');
    await cdp.send('Page.setInterceptFileChooserDialog', { enabled: true });
    await cdp.send('Browser.grantPermissions', { permissions: ['clipboardReadWrite', 'clipboardSanitizedWrite'] });
    const page = driver(cdp);
    const shapes = [['page', 'shape=page'], ['scrolling div', 'shape=scroller']];
    if (part === 'motion') {
      for (const [label, shape] of shapes) await reducedMotion(page, label, shape);
      return;
    }
    if (part === 'layout') {
      for (const [label, shape] of shapes) await layout(page, label, shape);
      return;
    }
    if (part === 'presses') {
      for (const [label, shape] of shapes) {
        await firsts(page, label, shape);
        await after(page, label, shape);
        await cards(page, label, shape);
      }
      return;
    }
    if (part === 'ends') {
      await ends(page, 'tall frame', 'shape=tall', -1200, 100);
      await ends(page, 'transform in the page', 'shape=page&transform=1', -1200, 100);
      await ends(page, 'transform in the scrolling div', 'shape=scroller&transform=1', -1200, 0);
      await sentinels(page);
      for (const [label, shape] of shapes) await theirs(page, label, shape);
      for (const [label, shape] of shapes) await panels(page, label, shape);
      for (const [label, shape] of shapes) await leaves(page, label, shape);
      return;
    }
    if (part) {
      for (const [label, shape] of shapes) {
        if (part === 'caret') await typing(page, label, shape);
        else {
          await areas(page, label, shape);
          await dialog(page, label, shape);
        }
      }
      return;
    }
    for (const [label, query] of [['page', 'shape=page'], ['scrolling div', 'shape=scroller'], ['frame', 'shape=frame']]) {
      await traversal(page, label, query);
      await still(page, label, query);
      await clicks(page, label, query);
      await given(page, label, query);
      await arrows(page, label, query);
    }
    await margins(page);
  });
} finally {
  closeServer();
}
assert.equal(failures.length, 0, `${failures.length} failed, ${passed} passed\n${failures.join('\n')}`);
console.log(`Verified ${passed} cases of ${part ?? 'focus'} coming into view in the canvas`);
