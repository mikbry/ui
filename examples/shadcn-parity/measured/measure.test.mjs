// Needs Chrome and a built reference (../build.sh): node --test measure.test.mjs
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test, { after } from 'node:test';
import { fileURLToPath } from 'node:url';
import { closeServer, evaluate, port, withPage } from '../measure-input-text.mjs';
import { generate } from './generate.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const temporary = mkdtempSync(join(tmpdir(), 'mikui-measured-'));
const specs = join(temporary, 'data');
cpSync(join(here, 'fixture/acme'), join(specs, 'acme'), { recursive: true });
after(() => {
  closeServer();
  rmSync(temporary, { recursive: true, force: true });
});

const read = path => JSON.parse(readFileSync(path, 'utf8'));
const tool = (component, ...flags) => spawnSync(process.execPath,
  [join(here, 'measure.mjs'), 'acme', component, '--dir', specs, ...flags], { encoding: 'utf8' });
const stylesheetFor = component => {
  const root = join(temporary, 'root');
  mkdirSync(join(root, 'crates/web'), { recursive: true });
  writeFileSync(join(root, 'crates/web/styles.css'), `/* generated: ${component}, start */\n/* generated: ${component}, end */\n`);
  return root;
};
const editSpec = (component, change) => {
  const path = join(specs, 'acme', `${component}.spec.json`);
  const spec = read(path);
  change(spec);
  writeFileSync(path, JSON.stringify(spec));
};

test('an invented system is measured, the same twice, and generated', () => {
  const first = tool('widget');
  assert.equal(first.status, 0, first.stderr);
  const again = tool('widget', '--check');
  assert.equal(again.status, 0, again.stderr);

  const part = read(join(specs, 'acme/widget.json')).parts['widget/block'];
  const { style, animations } = part.cells[part.base];
  assert.deepEqual([style['background-color'].token, style['background-color'].alpha], ['--wash', 0.6]);
  assert.equal(style['border-top-left-radius'].factor, 0.5);
  assert.equal(animations[0].duration, 3000);
  assert.deepEqual(animations[0].keyframes.map(frame => frame.offset), [0, 0.4, 1]);
  const easeInOut = [0.42, 0, 0.58, 1];
  assert.deepEqual(animations[0].keyframes.map(frame => [frame.properties.opacity, frame.easing]),
    [[{ own: '1' }, easeInOut], ['0.3', [0, 0, 1, 1]], [{ own: '1' }, easeInOut]]);
  // The container decides the width, the style the height.
  assert.deepEqual(style.width, { result: '200px' });
  assert.equal(style.height, '30px');
  assert.deepEqual(part.cells[part.base.replace('size=small', 'size=large')].style.width, { result: '300px' });
  assert.equal(part.overrides.pill[part.base].style['border-top-left-radius'], 'full');

  // The height and the transition set the part apart from a bare element, and
  // nothing generates them.
  const root = stylesheetFor('widget');
  assert.throws(() => generate(specs, root), /widget\/block: the property block-size cannot be generated/);
  editSpec('widget', spec => {
    spec.parts['widget/block'].instance = ['block-size', 'height'];
  });
  assert.equal(tool('widget').status, 0);
  assert.throws(() => generate(specs, root), /the property transition-duration/);
  editSpec('widget', spec => {
    for (const property of ['transition-behavior', 'transition-duration', 'transition-property']) {
      spec.excluded[property] = 'the renderers have no hover';
    }
  });
  assert.equal(tool('widget').status, 0);
  const files = generate(specs, root);
  const rust = files.get('crates/style/src/measured/acme/widget.rs');
  assert.match(rust, /Color::Tint\(Token::Wash, 0\.6\)/);
  assert.match(rust, /pub const BLOCK_OPACITY: Animation/);
  const css = files.get('crates/web/styles.css');
  assert.match(css, /var\(--corner, 20px\) \* 0\.5/);
  assert.match(css, /@keyframes mikui-widget-block/);
});

test('a keyframe the reference does not set is stored as the own value', () => {
  const measured = tool('lamp');
  assert.equal(measured.status, 0, measured.stderr);
  const part = read(join(specs, 'acme/lamp.json')).parts['lamp/root'];
  const { style, differs, animations } = part.cells[part.base];
  assert.ok(differs.includes('opacity'));
  assert.equal(style.opacity, '0.8');
  // The start is written as 1, the end is not written at all.
  assert.deepEqual(animations[0].keyframes.map(frame => frame.properties.opacity), ['1', '0.2', { own: '0.8' }]);

  rmSync(join(specs, 'acme/widget.json'), { force: true });
  const root = stylesheetFor('lamp');
  assert.throws(() => generate(specs, root), /lamp\/root: the property opacity cannot be generated/);
  editSpec('lamp', spec => { spec.parts['lamp/root'].instance = ['opacity']; });
  assert.equal(tool('lamp').status, 0);
  const files = generate(specs, root);
  assert.match(files.get('crates/style/src/measured/acme/lamp.rs'), /value: Some\(0\.2\)[^]*value: None/);
  const css = files.get('crates/web/styles.css');
  // Each frame multiplies with the opacity an application sets on the node.
  assert.match(css, /0% \{ opacity: calc\(var\(--mikui-node-opacity, 1\) \* 1\);/);
  assert.match(css, /50% \{ opacity: calc\(var\(--mikui-node-opacity, 1\) \* 0\.2\);/);
  assert.doesNotMatch(css, /100% \{/);
});

test('a property nothing explains fails until it is excluded with a reason', () => {
  const failed = tool('glow');
  assert.notEqual(failed.status, 0);
  assert.match(failed.stderr, /unexplained property box-shadow/);

  editSpec('glow', spec => { spec.excluded['box-shadow'] = 'colour inside a shadow'; });
  const passed = tool('glow');
  assert.equal(passed.status, 0, passed.stderr);
  const part = read(join(specs, 'acme/glow.json')).parts['glow/root'];
  assert.equal('box-shadow' in part.cells[part.base].style, false);

  editSpec('glow', spec => { spec.excluded['no-such-property'] = 'none'; });
  assert.match(tool('glow').stderr, /excluded but never read: no-such-property/);
});

test('a state that cannot be driven is refused', () => {
  editSpec('glow', spec => spec.states.push('hover'));
  assert.match(tool('glow').stderr, /unknown state hover/);
});

test('the DOM rule has the measured values, yields to a utility and stops for reduced motion', async () => {
  const part = read(join(here, 'shadcn-nova/skeleton.json')).parts['skeleton/root'];
  const measured = part.cells[part.base];
  const [animation] = measured.animations;
  const styles = readFileSync(resolve(here, '../../../crates/web/styles.css'), 'utf8');
  // The utility comes first and in the same layer: only its specificity can win.
  const sheet = `@layer mikui-defaults { .rounded-full { border-radius: calc(infinity * 1px); } }\n${styles}`;

  // Linear interpolation is not enough between keyframes: read the curve.
  const eased = ([x1, y1, x2, y2], time) => {
    const at = (a, b, t) => 3 * (1 - t) ** 2 * t * a + 3 * (1 - t) * t ** 2 * b + t ** 3;
    let low = 0, high = 1;
    for (let i = 0; i < 40; i++) at(x1, x2, (low + high) / 2) < time ? low = (low + high) / 2 : high = (low + high) / 2;
    return at(y1, y2, low);
  };
  await withPage(`http://127.0.0.1:${port}/measured/fixture/page.html?flow=ltr`, async cdp => {
    const emulate = value => cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value }] });
    const state = () => evaluate(cdp, `[...document.querySelectorAll('.skeleton')].map(e => {
      const s = getComputedStyle(e);
      return { fill: s.backgroundColor, radius: parseFloat(s.borderTopLeftRadius), name: s.animationName, duration: s.animationDuration };
    })`);
    await emulate('no-preference');
    await evaluate(cdp, `
      document.head.innerHTML = '<style></style>';
      document.querySelector('style').textContent = ${JSON.stringify(sheet)};
      document.body.innerHTML = '<div data-mikui-root><div class="skeleton"></div><div class="skeleton rounded-full"></div></div>';`);

    const [plain, round] = await state();
    assert.equal(plain.fill, measured.style['background-color'].value);
    assert.equal(plain.radius, parseFloat(measured.style['border-top-left-radius'].value));
    assert.ok(round.radius > 1e6, `rounded-full lost: ${round.radius}`);
    assert.equal(plain.name, 'mikui-skeleton');
    assert.equal(parseFloat(plain.duration) * 1000, animation.duration);
    const easings = await evaluate(cdp, `document.querySelector('.skeleton').getAnimations()[0].effect.getKeyframes().map(f => f.easing)`);
    assert.deepEqual(easings, animation.keyframes.map(frame => `cubic-bezier(${frame.easing.join(', ')})`));
    // An opacity on the element, as an opacity class sets it, is where the
    // pulse starts and ends. 0.15 is a time between two keyframes.
    const [start, middle] = animation.keyframes;
    for (const own of [1, 0.8]) {
      const low = Number(middle.properties.opacity);
      for (const [progress, expected] of [[0, own], [middle.offset, low],
        [0.15, own + (low - own) * eased(start.easing, 0.15 / middle.offset)]]) {
        const opacity = await evaluate(cdp, `(() => {
          const element = document.querySelector('.skeleton');
          element.style.opacity = ${own};
          const [running] = element.getAnimations();
          running.pause();
          running.currentTime = ${progress * animation.duration};
          return getComputedStyle(element).opacity;
        })()`);
        assert.ok(Math.abs(Number(opacity) - expected) < 1e-3, `${own} at ${progress}: ${opacity}, expected ${expected}`);
      }
    }

    await evaluate(cdp, `document.documentElement.setAttribute('data-mikui-reduced-motion', '')`);
    assert.equal((await state())[0].name, 'none', 'attribute');
    await evaluate(cdp, `document.documentElement.removeAttribute('data-mikui-reduced-motion')`);
    assert.equal((await state())[0].name, 'mikui-skeleton');
    await emulate('reduce');
    assert.equal((await state())[0].name, 'none', 'media query');
  });
});
