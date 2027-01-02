import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';
import { AUTOPLAY_MS, DAY, REPAINT_IMAGES, stillScripts } from './still-page.mjs';

/** A page with the scripts for `component`; `timers` is what reached the browser's own. */
function page(component) {
  const timers = [];
  const set = (run, ms, ...args) => { timers.push({ run, ms, args }); return timers.length; };
  const context = vm.createContext({ setTimeout: set, setInterval: set });
  vm.runInContext('globalThis.window = globalThis;', context);
  for (const source of stillScripts(component)) vm.runInContext(source, context);
  return { run: source => vm.runInContext(source, context), timers };
}

test('every page has the same day, whatever the day is', () => {
  const { run } = page('calendar');
  assert.deepEqual([...run('(d => [d.getFullYear(), d.getMonth() + 1, d.getDate(), d.getHours()])(new Date())')], [...DAY, 12]);
  assert.deepEqual([...run('(d => [d.getFullYear(), d.getMonth() + 1, d.getDate()])(new Date(Date.now()))')], DAY);
  assert.match(run('Date()'), new RegExp(`${DAY[0]} 12:`));
});

test('the time of that day goes on', async () => {
  const { run } = page('calendar');
  const before = run('Date.now()');
  await new Promise(done => setTimeout(done, 20));
  assert.ok(run('Date.now()') > before);
});

test('a given date stays as given, and dates stay dates', () => {
  const { run } = page('calendar');
  assert.equal(run('new Date(2025, 5, 12).getMonth()'), 5);
  assert.equal(run("new Date('2025-06-01').toISOString()"), '2025-06-01T00:00:00.000Z');
  assert.equal(run('Date.UTC(2025, 0)'), Date.UTC(2025, 0));
  assert.ok(run('new Date() instanceof Date && new Date(0) instanceof Date'));
  // Date libraries copy a date by its constructor, and some extend it.
  assert.equal(run('new (new Date(5).constructor)().getFullYear()'), DAY[0]);
  assert.ok(run('(class Zoned extends Date {}, new (class Zoned extends Date { zone() { return 1; } })().zone() === 1)'));
});

test('only the Carousel does not play by itself, and only its own delay is stopped', () => {
  for (const [component, runs] of [['carousel', 0], ['toast', 2]]) {
    const { run, timers } = page(component);
    run(`globalThis.ran = 0; setTimeout(() => ran++, ${AUTOPLAY_MS}); setInterval(() => ran++, ${AUTOPLAY_MS});`);
    for (const timer of timers) timer.run(...timer.args);
    assert.equal(run('ran'), runs, component);
  }
  const { run, timers } = page('carousel');
  assert.equal(run('globalThis.got = null; setTimeout(value => { got = value; }, 500, 7)'), 1, 'the id of the browser');
  timers[0].run(...timers[0].args);
  assert.equal(run('got'), 7);
});

test('the delay is the one of the examples', () => {
  const read = path => readFileSync(new URL(path, import.meta.url), 'utf8');
  assert.match(read('viewer-reference/examples/carousel-plugin.tsx'), new RegExp(`Autoplay\\(\\{ delay: ${AUTOPLAY_MS},`));
  assert.match(read('src/viewer_carousel.rs'), new RegExp(`autoplay\\(Duration::from_secs\\(${AUTOPLAY_MS / 1000}\\)\\)`));
});

test('each picture is hidden for a frame and then has its own style again', async () => {
  const image = style => ({
    attributes: style === null ? {} : { style },
    decode: async () => {},
    get style() {
      const { attributes } = this;
      return { get cssText() { return attributes.style ?? ''; }, set cssText(text) { attributes.style = text; } };
    },
    getAttribute(name) { return this.attributes[name] ?? null; },
    setAttribute(name, value) { this.attributes[name] = value; },
    removeAttribute(name) { delete this.attributes[name]; },
  });
  const images = [image(null), image('color: red')], seen = [];
  const requestAnimationFrame = run => { seen.push(images.map(i => i.getAttribute('style'))); setTimeout(run, 0); };
  await vm.runInNewContext(REPAINT_IMAGES, { document: { images }, requestAnimationFrame, setTimeout });
  assert.ok(seen[0].every(style => style.includes('visibility:hidden!important')), 'hidden while a frame is drawn');
  assert.match(seen[0][1], /^color: red;/);
  assert.deepEqual(seen.at(-1), [null, 'color: red'], 'drawn again with its own style');

  await vm.runInNewContext(REPAINT_IMAGES, { document: { images: [] }, setTimeout, requestAnimationFrame: () => assert.fail('a page without pictures waits for nothing') });
});
