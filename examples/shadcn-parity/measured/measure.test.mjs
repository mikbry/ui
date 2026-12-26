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
    [['1', easeInOut], ['0.3', [0, 0, 1, 1]], ['1', easeInOut]]);
  // The container decides the width, the style the height.
  assert.deepEqual(style.width, { result: '200px' });
  assert.equal(style.height, '30px');
  assert.deepEqual(part.cells[part.base.replace('size=small', 'size=large')].style.width, { result: '300px' });
  assert.equal(part.overrides.pill[part.base].style['border-top-left-radius'], 'full');

  const root = join(temporary, 'root');
  mkdirSync(join(root, 'crates/web'), { recursive: true });
  writeFileSync(join(root, 'crates/web/styles.css'), '/* generated: widget, start */\n/* generated: widget, end */\n');
  const files = generate(specs, root);
  const rust = files.get('crates/style/src/measured/acme/widget.rs');
  assert.match(rust, /Color::Tint\(Token::Wash, 0\.6\)/);
  assert.match(rust, /pub const BLOCK_OPACITY: Animation/);
  const css = files.get('crates/web/styles.css');
  assert.match(css, /var\(--corner, 20px\) \* 0\.5/);
  assert.match(css, /@keyframes mikui-widget-block/);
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
    for (const { offset, properties } of animation.keyframes.slice(0, -1)) {
      const opacity = await evaluate(cdp, `(() => {
        const element = document.querySelector('.skeleton');
        const [running] = element.getAnimations();
        running.pause();
        running.currentTime = ${offset * animation.duration};
        return getComputedStyle(element).opacity;
      })()`);
      assert.equal(opacity, properties.opacity, `at ${offset}`);
    }

    await evaluate(cdp, `document.documentElement.setAttribute('data-mikui-reduced-motion', '')`);
    assert.equal((await state())[0].name, 'none', 'attribute');
    await evaluate(cdp, `document.documentElement.removeAttribute('data-mikui-reduced-motion')`);
    assert.equal((await state())[0].name, 'mikui-skeleton');
    await emulate('reduce');
    assert.equal((await state())[0].name, 'none', 'media query');
  });
});
