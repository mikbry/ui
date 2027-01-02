// Needs Chrome and a built reference (../build.sh): node --test measure.test.mjs
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test, { after, suite } from 'node:test';
import { fileURLToPath } from 'node:url';
import { closeServer, evaluate, port, withPage } from '../measure-input-text.mjs';
import { generate } from './generate.mjs';
import {
  STATES, angleApart, angleOf, boxes, cellValues, drive, expand, fixedPoint, pageParts, round, verifiedPages,
} from './measure.mjs';
import { besideBox, pixelFault } from '../tabs-cells.mjs';
import { apart, bytes, fadedBorder, onCanvas } from './verify-canvas.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const temporary = mkdtempSync(join(tmpdir(), 'mikui-measured-'));
after(() => {
  closeServer();
  rmSync(temporary, { recursive: true, force: true });
});

const read = path => JSON.parse(readFileSync(path, 'utf8'));
// Tests run side by side: no child process may block, and no two of them
// share a folder.
const node = (...args) => new Promise((done, failed) => {
  const child = spawn(process.execPath, args);
  const output = { stdout: '', stderr: '' };
  for (const name of Object.keys(output)) child[name].setEncoding('utf8').on('data', text => { output[name] += text; });
  child.on('error', failed).on('close', status => done({ status, ...output }));
});
const cases = [];
const together = (name, run) => cases.push([name, run]);
// At most `size` of the jobs given to it run at once.
function limit(size) {
  const waiting = [];
  let running = 0;
  return async job => {
    if (running < size) running++;
    else await new Promise(go => waiting.push(go));
    try {
      return await job();
    } finally {
      waiting.length ? waiting.shift()() : running--;
    }
  };
}
// Each job starts up to three browsers.
// MEASURED_TEST_JOBS lowers it on a machine that is shared.
const browsers = limit(Number(process.env.MEASURED_TEST_JOBS) || Math.max(2, Math.min(5, availableParallelism() - 2)));
const measure = (...args) => browsers(() => node(join(here, 'measure.mjs'), ...args));

// A copy of the invented system, with the tool and the edits that work on it.
function invented() {
  const specs = mkdtempSync(join(temporary, 'data-'));
  cpSync(join(here, 'fixture/acme'), join(specs, 'acme'), { recursive: true });
  return {
    specs,
    tool: (component, ...flags) => measure('acme', component, '--dir', specs, ...flags),
    editSpec(component, change) {
      const path = join(specs, 'acme', `${component}.spec.json`);
      const spec = read(path);
      change(spec);
      writeFileSync(path, JSON.stringify(spec));
    },
  };
}
const stylesheetFor = component => {
  const root = mkdtempSync(join(temporary, 'root-'));
  mkdirSync(join(root, 'crates/web'), { recursive: true });
  writeFileSync(join(root, 'crates/web/styles.css'), `/* generated: ${component}, start */\n/* generated: ${component}, end */\n`);
  return root;
};

together('an invented system is measured, the same twice, and generated', async () => {
  const { specs, tool, editSpec } = invented();
  const first = await tool('widget');
  assert.equal(first.status, 0, first.stderr);
  const again = await tool('widget', '--check');
  assert.equal(again.status, 0, again.stderr);

  const part = read(join(specs, 'acme/widget.json')).parts['widget/block'];
  const base = part.base.light;
  const { style, animations } = part.cells[base];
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
  assert.deepEqual(part.cells[base.replace('size=small', 'size=large')].style.width, { result: '300px' });
  assert.equal(part.overrides.pill[base].style['border-top-left-radius'], 'full');

  // The spacing sets the part apart from a bare element, and nothing in the
  // renderers can say it: it must not be lost.
  const root = stylesheetFor('widget');
  assert.throws(() => generate(specs, root), /widget\/block: the property letter-spacing cannot be generated/);
  editSpec('widget', spec => { spec.excluded['letter-spacing'] = 'the renderers space no letters here'; });
  assert.equal((await tool('widget')).status, 0);
  const files = generate(specs, root);
  const rust = files.get('crates/style/src/measured/acme/widget.rs');
  assert.match(rust, /Color::Tint\(Token::Wash, 0\.6\)/);
  assert.match(rust, /pub const BLOCK_OPACITY: Animation/);
  assert.match(rust, /pub const fn block_height\(size: Size\) -> f32/);
  assert.match(rust, /pub const BLOCK_TRANSITION: Transition/);
  const css = files.get('crates/web/styles.css');
  assert.match(css, /var\(--corner, 20px\) \* 0\.5/);
  assert.match(css, /@keyframes mikui-widget-block/);
});

together('a keyframe the reference does not set is stored as the own value', async () => {
  const { specs, tool } = invented();
  const measured = await tool('lamp');
  assert.equal(measured.status, 0, measured.stderr);
  const part = read(join(specs, 'acme/lamp.json')).parts['lamp/root'];
  const { style, differs, animations } = part.cells[part.base.light];
  assert.ok(differs.includes('opacity'));
  assert.equal(style.opacity, '0.8');
  // The start is written as 1, the end is not written at all.
  assert.deepEqual(animations[0].keyframes.map(frame => frame.properties.opacity), ['1', '0.2', { own: '0.8' }]);

  const root = stylesheetFor('lamp');
  const files = generate(specs, root);
  // The part's own opacity, beside the animation of it.
  assert.match(files.get('crates/style/src/measured/acme/lamp.rs'), /pub const ROOT_OWN_OPACITY: f32 = 0\.8;/);
  assert.match(files.get('crates/style/src/measured/acme/lamp.rs'), /value: Some\(0\.2\)[^]*value: None/);
  const css = files.get('crates/web/styles.css');
  // Each frame multiplies with the opacity an application sets on the node.
  assert.match(css, /0% \{ opacity: calc\(var\(--mikui-node-opacity, 1\) \* 1\);/);
  assert.match(css, /50% \{ opacity: calc\(var\(--mikui-node-opacity, 1\) \* 0\.2\);/);
  assert.doesNotMatch(css, /100% \{/);
});

together('a turn is one number, its angle, and puts what is inside in motion', async () => {
  const { specs, tool } = invented();
  const measured = await tool('wheel');
  assert.equal(measured.status, 0, measured.stderr);
  const part = read(join(specs, 'acme/wheel.json')).parts['wheel/root'];
  const { animations, box } = part.cells[part.base.light];
  assert.deepEqual(animations[0].keyframes.map(frame => frame.properties.transform), [{ own: 'none' }, 'rotate(180deg)']);
  // Read with nothing moving: a turned box is larger one way and smaller the other.
  assert.deepEqual([box.width, box.height], [40, 20]);

  const files = generate(specs, stylesheetFor('wheel'));
  assert.match(files.get('crates/style/src/measured/acme/wheel.rs'),
    /pub const ROOT_ANGLE: Animation[^]*value: None[^]*value: Some\(180\.0\)/);
  const css = files.get('crates/web/styles.css');
  assert.match(css, /100% \{ transform: rotate\(180deg\);/);
  assert.match(css, /\[data-mikui-root\] \.wheel > \*\) \{\n +transform-origin: center;\n +animation: mikui-wheel 200ms/);
});

together('a transform other than a turn is not one number', async () => {
  const { specs, tool } = invented();
  const measured = await tool('slide');
  assert.equal(measured.status, 0, measured.stderr);
  assert.throws(() => generate(specs, stylesheetFor('slide')), /slide\/root: an animation that is not of one number/);
});

together('what is inherited, mixed or unequal by side is said so, and held back until it is rendered', async () => {
  const { specs, data, tool, editSpec } = await open('tile');
  const root = data.parts['tile/root'];
  const style = (tone, place) => expand(root)
    .find(([key]) => key.startsWith('theme=light,dir=ltr') && key.includes(`tone=${tone},place=${place}`))[1].style;
  assert.equal(style('plain', 'upper').color, 'inherit');
  assert.equal(style('loud', 'upper').color.token, '--wash');
  const { mix, share, space } = style('loud', 'upper')['background-color'];
  assert.deepEqual([mix, share, space], [['--wash', '--ink'], 0.2, 'oklch']);

  const output = stylesheetFor('tile');
  const sheetOf = files => files.get('crates/web/styles.css');
  const excluded = { display: 'box type', 'text-decoration': 'says the line again',
    '-webkit-text-decorations-in-effect': 'says the line again',
    ...Object.fromEntries(['-webkit-text-fill-color', '-webkit-text-stroke-color', 'caret-color', 'column-rule-color',
      'outline-color', 'row-rule-color', 'text-decoration-color', 'text-emphasis-color']
      .map(name => [name, 'follows the text colour'])),
    ...Object.fromEntries(['top', 'right', 'bottom', 'left', 'block-start', 'block-end', 'inline-start', 'inline-end']
      .map(side => [`border-${side}-style`, 'a solid line'])) };
  editSpec('tile', spec => Object.assign(spec.webOnly, { position: 'lets the z-index work' }));
  editSpec('tile', spec => Object.assign(spec.excluded, excluded));
  assert.equal((await tool('tile')).status, 0);
  const files = generate(specs, output);
  const rust = files.get('crates/style/src/measured/acme/tile.rs');
  assert.match(rust, /Inheritable::Inherited/);
  assert.match(rust, /Color::Mix\(Token::Wash, Token::Ink, 0\.2\)/);
  assert.match(rust, /ROOT_RADIUS|fn root_radius/);
  assert.match(rust, /Corners \{/);
  assert.match(rust, /fn root_border_width\([^)]*\) -> Edges/);
  assert.match(rust, /fn root_z_index\([^)]*\) -> Option<i32>/);
  assert.match(rust, /MARK_RADIUS_SOURCE: Option<ScaledRadius> = Some\(ScaledRadius \{\s+factor: 0\.5,\s+max: Some\(6\.0\)/);
  // Nothing is written for a component that no renderer draws yet.
  assert.equal(sheetOf(files), '/* generated: tile, start */\n/* generated: tile, end */\n');
  editSpec('tile', spec => { spec.rendered = true; });
  const css = sheetOf(generate(specs, output));
  assert.match(css, /color: inherit;/);
  assert.match(css, /color-mix\(in oklch, var\(--wash, [^;]+\), var\(--ink, [^;]+\) 20%\)/);
  assert.match(css, /\.tile > b:is\(\[data-tone=loud\] > \*\)/);
});

together('a property nothing explains fails until it is excluded with a reason', async () => {
  const { specs, tool, editSpec } = invented();
  const failed = await tool('glow');
  assert.notEqual(failed.status, 0);
  assert.match(failed.stderr, /unexplained property background-image/);

  editSpec('glow', spec => { spec.excluded['background-image'] = 'colours inside a gradient'; });
  const passed = await tool('glow');
  assert.equal(passed.status, 0, passed.stderr);
  const part = read(join(specs, 'acme/glow.json')).parts['glow/root'];
  assert.equal('background-image' in part.cells[part.base.light].style, false);

  editSpec('glow', spec => { spec.excluded['no-such-property'] = 'none'; });
  assert.match((await tool('glow')).stderr, /excluded but never read: no-such-property/);
});

together('a part a held pointer drags, with a ring its focus never shows', async () => {
  const { specs, tool, editSpec } = invented();
  const first = await tool('gauge');
  assert.equal(first.status, 0, first.stderr);
  const file = join(specs, 'acme/gauge.json');
  const data = read(file);
  const knob = data.parts['gauge/knob'];
  const cells = Object.fromEntries(expand(knob));
  const at = state => cells[`theme=light,dir=ltr,state=${state},way=flat`];
  // Held and left, the ring stays: all a press shows without hover. Under the
  // pointer it is what hover shows, so that state is left out.
  assert.equal(data.pressed, 'the same as hover');
  assert.equal(at('pressed'), undefined);
  assert.notEqual(at('pressed-away').style['box-shadow'], 'none');
  assert.deepEqual(at('focus'), at('rest'));
  assert.equal(typeof knob.instance.left, 'string');
  assert.ok(at('rest').style.left.instance);

  const root = stylesheetFor('gauge');
  const files = generate(specs, root);
  const rust = files.get('crates/style/src/measured/acme/gauge.rs');
  // The container decides one side of the bar, by the way it lies.
  assert.match(rust, /fn bar_width\(way: Way\) -> Option<f32>[^]*Way::Flat => None,\s*Way::Tall => Some\(4\.0\)/);
  assert.match(rust, /Color::Srgba\(\[255, 255, 255\], 1\.0\)/);
  const css = files.get('crates/web/styles.css');
  assert.match(css, /\.knob:active\) \{\s*box-shadow: 0px 0px 0px 3px/);
  assert.doesNotMatch(css, /:focus-visible/);
  assert.match(css, /\.gauge:not\(\[data-way=tall\]\)\) \{[^}]*width: auto;/);

  writeFileSync(file, readFileSync(file, 'utf8').replace('"12px"', '"13px"'));
  assert.notEqual((await tool('gauge', '--check')).status, 0);

  editSpec('gauge', spec => { delete spec.release; });
  assert.match((await tool('gauge')).stderr, /changed when it was pressed/);
  editSpec('gauge', spec => { spec.release = 'in place'; spec.specimen = '[data-seen={way}]'; });
  assert.match((await tool('gauge')).stderr, /"impossible" says focus(-hover)? shows nothing/);
});

together('positions are read without a panel, from sets of inputs', async () => {
  const { specs } = invented();
  const positions = (...flags) => browsers(() => node(join(here, 'positions.mjs'), 'acme', 'gauge-positions', '--dir', specs, ...flags));
  const first = await positions();
  assert.equal(first.status, 0, first.stderr);
  const again = await positions('--check');
  assert.equal(again.status, 0, again.stderr);
  const file = join(specs, 'acme/gauge-positions.json');
  const { cases } = read(file);
  // Two sets, each in both directions.
  assert.equal(cases.length, 10);
  const { bar, knobs } = cases.find(one => one.at === '50' && one.place === 'narrow' && one.dir === 'ltr');
  assert.equal(bar.width, 100);
  assert.equal(knobs.length, 2);
  assert.equal(knobs[0].x - bar.x, 50);
  assert.equal('side' in cases[0] || 'scroll' in cases[0], false);

  writeFileSync(file, readFileSync(file, 'utf8').replace('"width":100', '"width":101'));
  assert.notEqual((await positions('--check')).status, 0);
});

together('a state that cannot be driven is refused', async () => {
  const { tool, editSpec } = invented();
  editSpec('glow', spec => spec.states.push('swipe'));
  assert.match((await tool('glow')).stderr, /unknown state swipe/);
});

together('the DOM rule has the measured values, yields to a utility and stops for reduced motion', async () => {
  const part = read(join(here, 'shadcn-nova/skeleton.json')).parts['skeleton/root'];
  const measured = part.cells[part.base.light];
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

// Draws every cell of the data with the generated DOM rules alone, drives its
// state and compares, in the order the rules are written in and in the
// opposite one. `element` returns, for the values of a cell, the markup, the
// selector of the control and that of what the pointer rests on.
async function drawnAsMeasured(data, styles, element, { boxed = true } = {}) {
  const parts = Object.entries(data.parts).map(([id, part]) => ({
    id, pseudo: /::[\w-]+$/.exec(part.web)?.[0] ?? null, cells: new Map(expand(part)),
  // Boxes are relative to the root part's.
  })).sort((a, b) => b.id.endsWith('/root') - a.id.endsWith('/root'));
  const all = [...parts[0].cells.keys()];
  const specimen = key => {
    const { state, ...at } = cellValues(key);
    return element(at, Object.values(at).join('-'));
  };
  // One page for each theme and order of the rules, side by side.
  const themes = [...new Set(all.map(key => cellValues(key).theme))];
  const jobs = themes.flatMap(theme => [false, true].map(reversed =>
    ({ reversed, keys: all.filter(key => cellValues(key).theme === theme) })));
  const counts = await Promise.all(jobs.map(({ reversed, keys }) => browsers(async () => {
    const markup = [...new Map(keys.map(key => [specimen(key).focus, [key, specimen(key)]])).values()].map(([key, one]) => {
      const { theme, dir } = cellValues(key);
      const variables = Object.entries(data.variables[theme]).map(([name, value]) => `${name}: ${value}`).join(';');
      return `<div data-mikui-root class="${theme === 'dark' ? 'dark' : ''}" dir="${dir}" style='${variables}; margin: 20px'>${one.markup}</div>`;
    }).join('');

    let compared = 0;
    await withPage(`http://127.0.0.1:${port}/measured/fixture/page.html?flow=ltr`, async cdp => {
      await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
      await cdp.send('DOM.enable');
      // Every rule list of the generated layers, turned around, and the one for
      // hover, which stays after the others.
      const moved = await evaluate(cdp, `(() => {
        document.head.innerHTML = '<style></style>';
        document.body.innerHTML = ${JSON.stringify(markup)};
        const style = document.querySelector('style');
        style.textContent = ${JSON.stringify(styles)};
        if (!${reversed}) return 0;
        let moved = 0;
        for (const layer of style.sheet.cssRules) {
          if (!(layer instanceof CSSLayerBlockRule)) continue;
          const hovered = [...layer.cssRules].filter(rule => rule instanceof CSSMediaRule && rule.conditionText === '(hover: hover)');
          for (const list of [...hovered, layer]) {
            const texts = [...list.cssRules].filter(rule => rule.cssText.includes('[data-mikui-root]')
              && rule instanceof CSSStyleRule).map(rule => rule.cssText);
            for (let i = list.cssRules.length - 1; i >= 0; i--) {
              if (texts.includes(list.cssRules[i].cssText)) list.deleteRule(i);
            }
            for (const text of texts) list.insertRule(text, 0);
            moved += texts.length;
          }
        }
        return moved;
      })()`);
      if (reversed) assert.ok(moved > 10, `${moved} rules turned around`);
      const wrong = [];
      for (const state of Object.keys(STATES)) {
        const instances = keys.filter(key => cellValues(key).state === state).map(key => ({ key, ...specimen(key) }));
        if (!instances.length) continue;
        const readCell = async ({ key, focus, pointer }) => {
          const wanted = parts.map(part => {
            const cell = part.cells.get(key);
            return {
              pseudo: part.pseudo,
              properties: Object.fromEntries([...cell.differs, ...cell.target].filter(property => property in cell.style)
                .map(property => [property, cell.style[property]])
                .filter(([, value]) => !['result', 'inherited', 'instance'].some(mark => value?.[mark] !== undefined))),
              box: cell.box,
            };
          });
          const found = await evaluate(cdp, `(() => {
            for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
            const element = document.querySelector(${JSON.stringify(focus)});
            const pointer = document.querySelector(${JSON.stringify(pointer)});
            return ${JSON.stringify(wanted)}.map(({ pseudo, properties }, i) => {
              const style = getComputedStyle(pointer === element ? element : i ? element : pointer, pseudo);
              return Object.fromEntries(Object.keys(properties).map(p => [p, style.getPropertyValue(p)]));
            });
          })()`);
          const rects = boxed ? await boxes(cdp, parts.map(part => ({ selector: focus, pseudo: part.pseudo }))) : [];
          wanted.forEach(({ pseudo, properties, box }, i) => {
            for (const [property, value] of Object.entries(properties)) {
              compared++;
              const expected = property === 'content' && value === 'normal' && pseudo ? '""' : text(value);
              if (!same(expected, found[i][property])) wrong.push(`${key} ${parts[i].id} ${property}: ${expected}, found ${found[i][property]}`);
            }
            if (!boxed) return;
            const ours = { x: rects[i].x - rects[0].x, y: rects[i].y - rects[0].y, width: rects[i].width, height: rects[i].height };
            for (const name of Object.keys(box)) {
              if (Math.abs(box[name] - ours[name]) > 0.1) wrong.push(`${key} ${parts[i].id} box ${name}: ${box[name]}, found ${ours[name]}`);
            }
          });
        };
        assert.deepEqual(await drive(cdp, evaluate, state, instances, readCell), [], state);
      }
      assert.equal(wrong.length, 0, `reversed=${reversed}: ${wrong.length} differences\n${wrong.slice(0, 40).join('\n')}`);
    });
    return compared;
  })));
  return counts.reduce((sum, count) => sum + count, 0);
}

together('a press that changes the live state of a control is refused', async () => {
  const page = script => `data:text/html,${encodeURIComponent(`<html data-smoke="pass"><input type="checkbox"><script>${script}</script>`)}`;
  const press = script => browsers(() => withPage(page(script), cdp =>
    drive(cdp, evaluate, 'pressed', [{ pointer: 'input', focus: 'input' }], async () => {}), { coldStart: true }));
  assert.deepEqual(await press(''), []);
  // No attribute says that it is checked now.
  await assert.rejects(press(`document.querySelector('input').onpointerdown = event => { event.target.checked = true; };`),
    /input changed when it was pressed/);
});

// A measured value as a computed style reads it.
function text(value) {
  if (Array.isArray(value)) {
    return value.filter(({ x, y, blur, spread }) => [x, y, blur, spread].some(length => parseFloat(length)))
      .map(({ color, x, y, blur, spread, inset }) => `${color.value} ${x} ${y} ${blur} ${spread}${inset ? ' inset' : ''}`)
      .join(', ') || 'none';
  }
  return value?.value ?? value;
}

function same(expected, found) {
  if (expected === 'full') return parseFloat(found) > 1e6;
  // A minimum of `auto` reads as 0px outside a flex or grid layout.
  if (expected === 'auto' && found === '0px') return true;
  if (/^-?[\d.]+px$/.test(expected)) return Math.abs(parseFloat(expected) - parseFloat(found)) < 0.02;
  return round(found) === expected;
}

const sheet = () => readFileSync(resolve(here, '../../../crates/web/styles.css'), 'utf8');

together('the DOM rules of the Switch and its card give every measured cell, in any order', async () => {
  await Promise.all(['switch', 'choice-card'].map(async component => {
    const data = read(join(here, `shadcn-nova/${component}.json`));
    const card = component === 'choice-card';
    const compared = await drawnAsMeasured(data, sheet(), (at, id) => {
      const input = `<input class="switch" type="checkbox" role="switch" data-size="${at.size}" id="${id}"`
        + `${at.checked === 'true' ? ' checked' : ''}${at.disabled === 'true' ? ' disabled' : ''}`
        + `${at.invalid === 'true' ? ' aria-invalid="true"' : ''}>`;
      const inCard = card || at.card === 'true';
      return {
        markup: inCard ? `<label class="field-option" data-specimen="${id}">${input} x</label>` : input,
        focus: `[id="${id}"]`,
        pointer: card ? `[data-specimen="${id}"]` : `[id="${id}"]`,
      };
      // The card's box follows its content, which is not the measured one.
    }, { boxed: !card });
    assert.ok(compared > 1000, `${component}: ${compared} compared`);
  }));
});

// The invented control, alone in its data folder.
function dial() {
  const directory = mkdtempSync(join(temporary, 'dial-'));
  cpSync(join(here, 'fixture/acme/system.json'), join(directory, 'acme/system.json'));
  cpSync(join(here, 'fixture/acme/dial.spec.json'), join(directory, 'acme/dial.spec.json'));
  const run = (...flags) => measure('acme', 'dial', '--dir', directory, ...flags);
  return { directory, run, data: join(directory, 'acme/dial.json'), spec: join(directory, 'acme/dial.spec.json') };
}

together('states are really driven, and the smallest axes are found', async () => {
  const { directory, run, data } = dial();
  const first = await run();
  assert.equal(first.status, 0, first.stderr);
  const again = await run('--check');
  assert.equal(again.status, 0, again.stderr);

  const measured = read(data);
  const root = new Map(expand(measured.parts['dial/root']));
  const shadow = state => text(root.get(`theme=light,dir=ltr,state=${state},size=small,checked=false`).style['box-shadow']);
  assert.equal(shadow('rest'), 'none');
  assert.match(shadow('hover'), /0px 0px 0px 2px$/);
  assert.match(shadow('focus'), /\/ 0\.4\) 0px 0px 0px 4px$/);
  assert.equal(shadow('focus-hover'), shadow('focus'));
  const knob = new Map(expand(measured.parts['dial/knob']));
  const on = knob.get('theme=light,dir=ltr,state=rest,size=big,checked=true');
  assert.equal(on.style.translate, 'calc(100% - 1px)');
  // The knob is in its place with the translation applied.
  assert.deepEqual(on.box, { x: 9, y: 0, width: 10, height: 10 });

  const root_ = mkdtempSync(join(temporary, 'root-'));
  mkdirSync(join(root_, 'crates/web'), { recursive: true });
  writeFileSync(join(root_, 'crates/web/styles.css'), '/* generated: dial, start */\n/* generated: dial, end */\n');
  // Nothing is left to the DOM rules alone unless the spec says why.
  const kept = readFileSync(data, 'utf8');
  const unlisted = JSON.parse(kept);
  delete unlisted.webOnly.appearance;
  writeFileSync(data, JSON.stringify(unlisted));
  assert.throws(() => generate(directory, root_), /the property appearance cannot be generated/);
  writeFileSync(data, kept);
  const files = generate(directory, root_);
  const rust = files.get('crates/style/src/measured/acme/dial.rs');
  for (const signature of ['root_width(size: Size) -> f32', 'root_fill(checked: bool) -> Paint',
    "root_shadows(focus: bool, hover: bool) -> &'static [Shadow]", 'knob_translation(checked: bool) -> Translation']) {
    assert.ok(rust.includes(`pub const fn ${signature}`), signature);
  }
  assert.match(rust, /pub const KNOB_WIDTH: f32 = 10\.0;/);
  const css = files.get('crates/web/styles.css');
  assert.match(css, /\.dial-control:not\(:checked\)\)::before \{\n    translate: none;/);
  assert.match(css, /\.dial-control:checked\)::before \{\n    translate: calc\(100% - 1px\);/);
  // Only what decides a property is in the condition of its rule.
  const widths = css.split('}').filter(rule => /\n    width: (40|60)px;/.test(rule));
  assert.equal(widths.length, 2);
  for (const rule of widths) assert.doesNotMatch(rule, /checked|hover|focus|dark/);

  const compared = await drawnAsMeasured(measured, css, (at, id) => ({
    markup: `<input class="dial-control" type="checkbox" id="${id}" data-size="${at.size}"${at.checked === 'true' ? ' checked' : ''}>`,
    focus: `[id="${id}"]`,
    pointer: `[id="${id}"]`,
  }));
  assert.ok(compared > 500, `${compared} compared`);

  // A value changed by hand, in what is generated or in the data, fails the check.
  for (const [path, content] of files) {
    mkdirSync(join(root_, path, '..'), { recursive: true });
    writeFileSync(join(root_, path), content);
  }
  const check = () => node(join(here, 'generate.mjs'), '--check', '--dir', directory, '--root', root_);
  const clean = await check();
  assert.equal(clean.status, 0, clean.stderr);
  for (const [path, from, to] of [
    ['crates/style/src/measured/acme/dial.rs', 'f32 = 10.0', 'f32 = 11.0'],
    ['crates/web/styles.css', 'width: 40px', 'width: 41px'],
  ]) {
    const before = readFileSync(join(root_, path), 'utf8');
    writeFileSync(join(root_, path), before.replace(from, to));
    const failed = await check();
    assert.equal(failed.status, 1, path);
    assert.match(failed.stderr, new RegExp(path));
    writeFileSync(join(root_, path), before);
  }
});

together('a state that is not reached, or is wrongly called unreachable, fails', async () => {
  const { run, spec } = dial();
  const original = readFileSync(spec, 'utf8');
  const changed = async change => {
    const value = JSON.parse(original);
    change(value);
    writeFileSync(spec, JSON.stringify(value));
    const failed = await run();
    writeFileSync(spec, original);
    assert.notEqual(failed.status, 0);
    return failed.stderr;
  };
  assert.match(await changed(value => { value.drive.focus = '.lamp'; value.axes = { size: ['small'], checked: ['false'] }; }),
    /focus never reached \.lamp/);
  assert.match(await changed(value => { value.unreachable = [{ state: 'focus', size: 'big' }, { state: 'focus-hover', size: 'big' }]; }),
    /focus reaches #dial-big-false, which "unreachable" lists/);
});

const open = async component => {
  const { specs, tool, editSpec } = invented();
  const measured = await tool(component);
  assert.equal(measured.status, 0, measured.stderr);
  const again = await tool(component, '--check');
  assert.equal(again.status, 0, again.stderr);
  return { specs, tool, editSpec, data: read(join(specs, `acme/${component}.json`)) };
};

together('a panel drawn elsewhere is opened by real input and its parts are read', async () => {
  const { specs, data } = await open('sheet');
  const rows = new Map(expand(data.parts['sheet/row']));
  const row = (state, name) => rows.get(`theme=light,dir=ltr,state=${state},way=down,row=${name}`);
  // What is highlighted is read on the element: by the opening, the pointer or
  // the keyboard.
  assert.deepEqual([row('rest', 'one'), row('left', 'one'), row('rest', 'two'), row('hover', 'two'), row('focus', 'two')]
    .map(cell => cell.highlighted), [true, false, false, true, true]);
  // The width is the opener's, which the layout decides.
  const panel = new Map(expand(data.parts['sheet/panel'])).get('theme=light,dir=ltr,state=rest,way=down,row=one');
  assert.deepEqual(panel.style.width, { result: '160px' });
  assert.deepEqual(panel.animations, []);

  const root = stylesheetFor('sheet');
  // Only the excluded list may be needed for what the panel is placed with.
  const files = generate(specs, root);
  const rust = files.get('crates/style/src/measured/acme/sheet.rs');
  assert.match(rust, /pub const fn row_fill\(highlighted: bool\) -> Paint/);
  assert.match(files.get('crates/web/styles.css'), /\.sheet-row\[data-lit\]\)/);
});

together('an opening and a closing are read, and differ by an axis', async () => {
  const { specs, data } = await open('flap');
  const cells = new Map(expand(data.parts['flap/panel']));
  const cell = way => cells.get(`theme=light,dir=ltr,state=rest,way=${way}`);
  const from = way => cell(way).enter[0].keyframes[0].properties.transform;
  assert.match(from('down'), /^translate3d\(0px, -6px, 0px\) scale3d\(0\.5/);
  assert.match(from('up'), /^translate3d\(0px, 6px, 0px\)/);
  assert.equal(cell('down').enter[0].duration, 100);
  assert.equal(cell('down').leave[0].duration, 80);

  const files = generate(specs, stylesheetFor('flap'));
  const rust = files.get('crates/style/src/measured/acme/flap.rs');
  assert.match(rust, /pub const fn panel_enter_translate_y\(way: Way\) -> Animation/);
  assert.match(rust, /pub const PANEL_ENTER_SCALE: Animation/);
  assert.match(rust, /pub const PANEL_LEAVE_OPACITY: Animation/);
  // Nothing moves it sideways.
  assert.doesNotMatch(rust, /TRANSLATE_X|translate_x/);
  const css = files.get('crates/web/styles.css');
  assert.match(css, /\.flap\[data-way=up\]\[data-open\]\) \{/);
  assert.match(css, /\.flap\[data-closed\]\) \{/);
  assert.equal(css.match(/@keyframes/g).length, 3);
});

together('a panel that never opens, or a press that would not open one, is an error', async () => {
  const { tool, editSpec } = invented();
  editSpec('sheet', spec => { spec.open.press = '.lamp'; });
  const failed = await tool('sheet');
  assert.notEqual(failed.status, 0);
  assert.match(failed.stderr, /\.lamp opened no panel \.sheet/);

  // "impossible" must be true: the press has to open the panel while held.
  editSpec('sheet', spec => { spec.open.press = '.opener[data-way={way}]'; spec.impossible = { pressed: 'it opens' }; });
  assert.equal((await tool('sheet')).status, 0);
});

together('an element the pointer passes through keeps its focus, and an outline is said', async () => {
  const { specs, tool, editSpec, data } = await open('tag');
  assert.ok(data.parts['tag/root']);
  const empty = '/* generated: tag, start */\n/* generated: tag, end */\n';
  // Not drawn yet: no rule is put in the stylesheet.
  const root = stylesheetFor('tag');
  const files = generate(specs, root);
  assert.equal(files.get('crates/web/styles.css'), empty);
  const rust = files.get('crates/style/src/measured/acme/tag.rs');
  for (const item of ['root_gap(loose: bool) -> f32', "root_outline_style(focus: bool) -> &'static str",
    'root_outline_width(focus: bool) -> f32', 'root_outline_color(focus: bool) -> Paint']) {
    assert.ok(rust.includes(`pub const fn ${item}`), item);
  }
  assert.match(rust, /pub const ROOT_FONT_WEIGHT: f32 = 600\.0;/);
  // Focus with hover, which the pointer cannot reach here, looks like focus.
  const arm = state => rust.slice(rust.indexOf('fn root_shadows')).split(`(${state}) => `)[1].split('\n        (')[0];
  assert.equal(arm('true, true, true').split('\n    }\n}')[0], arm('true, true, false'));

  editSpec('tag', spec => { delete spec.rendered; });
  assert.match(generate(specs, root).get('crates/web/styles.css'), /justify-content: flex-start;/);

  editSpec('tag', spec => { spec.unreachable.push({ state: 'focus-hover', loose: 'true' }); });
  const failed = await tool('tag');
  assert.notEqual(failed.status, 0);
  assert.match(failed.stderr, /focus-hover reaches #tag-true-false, which "unreachable" lists/);
});

const region = 'crates/web/styles.css';

together('lengths that follow a variable, and boxes that are not alike on every side', async () => {
  const { specs, data, editSpec } = await open('tray');
  const cell = (part, size) => new Map(expand(data.parts[part])).get(`theme=light,dir=ltr,state=rest,size=${size}`);
  const follows = (factor, value) => ({ follows: '--gutter', factor, value });
  assert.deepEqual(data.lengths, { '--gutter': { part: 'tray/root', web: '--mikui-tray-gutter' } });
  assert.deepEqual([cell('tray/root', 'big').lengths, cell('tray/root', 'small').lengths],
    [{ '--gutter': '16px' }, { '--gutter': '12px' }]);
  assert.equal(cell('tray/head', 'big').lengths, undefined);
  assert.deepEqual(cell('tray/root', 'small').style['row-gap'], follows(1, '12px'));
  assert.deepEqual(cell('tray/foot', 'big').style['padding-top'], follows(0.5, '8px'));
  assert.equal(cell('tray/foot', 'small').style['padding-bottom'], '0px');
  // The content decides the height, which moves with the variable too.
  assert.ok(cell('tray/head', 'big').style.height.result);
  assert.ok(cell('tray/root', 'big').style.height.result);

  const root = stylesheetFor('tray');
  const files = generate(specs, root);
  const rust = files.get('crates/style/src/measured/acme/tray.rs');
  for (const line of [
    'pub const fn root_gutter_length(size: Size) -> f32 {',
    'Size::Big => 16.0,',
    'Size::Small => 12.0,',
    '/// Multiples of [`root_gutter_length`].\npub const ROOT_PADDING_SCALE: Edges = Edges {\n    top: 1.0,\n    right: 0.0,',
    '/// Multiples of [`root_gutter_length`].\npub const ROOT_GAP_SCALE: f32 = 1.0;',
    'pub const fn foot_padding_scale(size: Size) -> Edges {',
    'bottom: 0.0,',
    'pub const HEAD_PADDING_SCALE: Edges',
    'pub const ROOT_RADIUS: Radius = Radius::Px(12.0);',
    'pub const HEAD_RADIUS: Corners = Corners {\n    top_left: Radius::Px(12.0),\n    top_right: Radius::Px(12.0),\n    bottom_right: Radius::Px(0.0),',
    'pub const FOOT_BORDER_WIDTH: Edges = Edges {\n    top: 1.0,\n    right: 0.0,',
    'pub const FOOT_BORDER_COLOR: Paint',
    'light: Color::Token(Token::Wash)',
    'pub const HEAD_FONT_WEIGHT: f32 = 500.0;',
    'use crate::element::{Corners, Edges, Paint, Radius, Shadow};',
  ]) assert.ok(rust.includes(line), `${line}\n${rust}`);
  assert.doesNotMatch(rust, /_PADDING: |_GAP: |HEIGHT|BORDER_WIDTH: f32/);

  const css = files.get(region);
  assert.match(css, /--mikui-tray-gutter: 16px;/);
  assert.match(css, /--mikui-tray-gutter: 12px;/);
  assert.match(css, /padding-top: calc\(var\(--mikui-tray-gutter, 16px\) \* 0\.5\);/);
  assert.match(css, /gap: var\(--mikui-tray-gutter, 16px\);/);

  // The rules alone give every measured length, and the followers move when a
  // caller changes the variable.
  const markup = ['big', 'small'].map(size => `<div data-mikui-root data-tray="${size}" style="${Object.entries(data.variables.light)
    .map(([name, value]) => `${name}: ${value}`).join(';')}"><div class="tray" id="${size}"><div class="tray-head">Title</div>`
    + '<div class="tray-foot">x</div></div></div>').join('');
  await browsers(() => withPage(`http://127.0.0.1:${port}/measured/fixture/page.html?flow=ltr`, async cdp => {
    const lengths = (size, own) => evaluate(cdp, `(() => {
      const tray = document.getElementById('${size}');
      tray.style.cssText = '${own}';
      return [['', ['row-gap', 'padding-top']], ['.tray-head', ['padding-left', 'font-weight', 'border-top-left-radius']],
        ['.tray-foot', ['padding-top', 'padding-right', 'padding-bottom', 'border-top-width', 'border-top-style',
          'border-left-width']]].map(([part, names]) => {
        const style = getComputedStyle(part ? tray.querySelector(part) : tray);
        return names.map(name => style.getPropertyValue(name));
      });
    })()`);
    await evaluate(cdp, `document.head.innerHTML = '<style></style>'; document.body.innerHTML = ${JSON.stringify(markup)};
      document.querySelector('style').textContent = ${JSON.stringify(css)}; true`);
    assert.deepEqual(await lengths('big', ''),
      [['16px', '16px'], ['16px', '500', '12px'], ['8px', '16px', '16px', '1px', 'solid', '0px']]);
    assert.deepEqual(await lengths('small', ''),
      [['12px', '12px'], ['12px', '500', '12px'], ['6px', '12px', '0px', '1px', 'solid', '0px']]);
    assert.deepEqual(await lengths('big', '--mikui-tray-gutter: 40px'),
      [['40px', '40px'], ['40px', '500', '12px'], ['20px', '40px', '40px', '1px', 'solid', '0px']]);
  }));

  // A component that no renderer draws yet has its values and no rules.
  editSpec('tray', spec => { spec.rendered = false; });
  const unrendered = stylesheetFor('other');
  const without = generate(specs, unrendered);
  assert.equal(without.get(region), readFileSync(join(unrendered, region), 'utf8'));
  assert.ok(without.get('crates/style/src/measured/acme/tray.rs').includes('HEAD_RADIUS'));

  // A reference that colours every border gives a bare element that colour
  // too: it is said with the widths all the same.
  const uncoloured = structuredClone(data);
  for (const base of Object.values(uncoloured.parts['tray/foot'].base)) {
    const cell = uncoloured.parts['tray/foot'].cells[base];
    cell.differs = cell.differs.filter(property => !/^border-.+-color$/.test(property));
  }
  writeFileSync(join(specs, 'acme/tray.json'), JSON.stringify(uncoloured));
  assert.match(generate(specs, unrendered).get('crates/style/src/measured/acme/tray.rs'),
    /FOOT_BORDER_COLOR: Paint = Paint::Themed \{\n    light: Color::Token\(Token::Wash\)/);

  // A fixed length beside a factor cannot be said, drawn or not.
  const file = join(specs, 'acme/tray.json');
  for (const base of Object.values(data.parts['tray/head'].base)) data.parts['tray/head'].cells[base].style['padding-top'] = '7px';
  writeFileSync(file, JSON.stringify(data));
  assert.throws(() => generate(specs, unrendered), /tray\/head: padding with "7px" beside a factor of --gutter cannot be generated/);
});

together('a length that is no multiple of its variable, or has two sources, is refused', async () => {
  const { specs, tool, editSpec } = invented();
  const path = join(specs, 'acme/tray.spec.json');
  const original = readFileSync(path, 'utf8');
  const changed = async change => {
    writeFileSync(path, original);
    editSpec('tray', change);
    return tool('tray');
  };
  const extra = name => spec => { spec.parts[`tray/${name}`] = { selector: `[data-tray={size}] .tray-${name}`, web: `.tray-${name}` }; };
  const refused = async change => {
    const run = await changed(change);
    assert.notEqual(run.status, 0);
    return run.stderr;
  };
  assert.match(await refused(extra('odd')), /padding\S*: \d+px \(is not a multiple of --gutter\)/);
  assert.match(await refused(extra('torn')), /margin\S*: \d+px \(follows two sources\)/);
  assert.match(await refused(spec => { spec.lengths['--idle'] = { part: 'tray/root', web: '--mikui-tray-idle' }; }),
    /does not set --idle/);

  // It is measured, and only a padding or a gap can be said as a multiple.
  const margin = await changed(extra('aside'));
  assert.equal(margin.status, 0, margin.stderr);
  assert.throws(() => generate(specs, stylesheetFor('tray')), /tray\/aside: a length that follows --gutter here cannot be generated/);
});

suite('the measured values', { concurrency: true }, () => {
  for (const [name, run] of cases) test(name, run);
});

test('the parts of CI compare every page once, and take about the same time', () => {
  const workflow = readFileSync(join(here, '../../../.github/workflows/ci.yml'), 'utf8');
  const count = Number(/measured\/verify\.mjs --part \$\{\{ matrix\.part \}\}\/(\d+)/.exec(workflow)[1]);
  const entries = verifiedPages(here);
  const parts = pageParts(entries, count);
  assert.equal(parts.length, count);
  assert.ok(entries.some(entry => entry.name === 'shadcn-nova/tabs-trigger dark rtl'));
  assert.deepEqual(parts.flatMap(part => [...part.names]).sort(), entries.map(entry => entry.name).sort());

  const mean = entries.reduce((sum, entry) => sum + entry.seconds, 0) / count;
  const longest = Math.max(...parts.map(part => part.seconds));
  assert.ok(longest <= 1.25 * mean, `the longest part has ${longest} s, the mean is ${mean} s`);
});

test('pixels beyond an edge of the canvas are not taken for read', () => {
  const canvas = { x: 0, y: 0, width: 320, height: 3200 };
  const clip = { x: 14, y: 14, width: 84, height: 56 };
  assert.ok(onCanvas(clip, canvas));
  assert.ok(onCanvas({ ...clip, x: 236, y: 3144 }, canvas));
  for (const moved of [{ x: 237 }, { y: 3145 }, { x: -1 }, { y: -1 }]) {
    assert.ok(!onCanvas({ ...clip, ...moved }, canvas), JSON.stringify(moved));
  }
});

test('a faded border is held to what its CSS says where the browser rounds twice', () => {
  const white = [1, 1, 1], border = 'red';
  const colors = new Map([['red', [231 / 255, 0, 11 / 255, 1]], ['thin', [1, 0, 0, 0.2]]]);
  const style = { opacity: '0.5', 'border-top-color': border };
  const css = fadedBorder(style, colors, white);
  assert.equal(bytes(css), '243 128 133');
  // The software browser's own pixel, and one that would be wrong.
  assert.equal(apart(css, [242 / 255, 126 / 255, 132 / 255]), 2);
  assert.ok(apart(css, [240 / 255, 124 / 255, 130 / 255]) > 2);
  assert.equal(fadedBorder({ ...style, opacity: '1' }, colors, white), undefined);
  assert.equal(fadedBorder({ ...style, 'border-top-color': 'thin' }, colors, white), undefined);
});

test('a pixel of the Tabs is held to what its CSS says where a software browser rounds', () => {
  const grey = level => [level / 255, level / 255, level / 255];
  const colors = { black: [0, 0, 0, 0.1], ring: [161 / 255, 161 / 255, 161 / 255, 0.5] };
  const layer = (color, y, blur, spread) => ({ color, x: '0px', y: `${y}px`, blur: `${blur}px`, spread: `${spread}px` });
  const drop = [layer('black', 1, 3, 0), layer('black', 1, 2, -1)];
  // The middle of the pixel beside the selected trigger, in a light list.
  const beside = shadow => besideBox([-1.5, 12.5], [0, 0, 50, 25], shadow, name => colors[name], grey(245));
  const rest = beside(drop), focus = beside([layer('ring', 0, 0, 3), ...drop]);
  assert.equal(bytes(rest), '241 241 241');
  assert.equal(bytes(focus), '201 201 201');
  assert.equal(bytes(beside([])), '245 245 245');

  // What CI shows: the reference, ours, what CSS says and how far the browser is.
  for (const [reference, found, color, off] of [[242, 240, rest, 1], [202, 200, focus, 1], [131, 133, grey(132.52), 2]]) {
    const css = { color, off };
    assert.equal(pixelFault(grey(reference), grey(found), { rounds: true, css }), undefined);
    // Not with a graphics card, and not without a colour to hold it to.
    assert.deepEqual(pixelFault(grey(reference), grey(found), { css }), [bytes(grey(reference)), bytes(grey(found))]);
    assert.ok(pixelFault(grey(reference), grey(found), { rounds: true }));
    // One step further from that colour than allowed, ours or the reference's.
    const away = Math.sign(found - reference), level = Math.round(color[0] * 255);
    assert.ok(pixelFault(grey(reference), grey(level + 2 * away), { rounds: true, css }));
    assert.ok(pixelFault(grey(level - (off + 1) * away), grey(found), { rounds: true, css }));
  }

  const tail = { tail: true, rounds: true };
  assert.equal(pixelFault(grey(242), grey(243), tail), undefined);
  assert.equal(pixelFault(grey(241), grey(243), tail), undefined);
  assert.ok(pixelFault(grey(242), grey(243), { tail: true }));
  assert.ok(pixelFault(grey(242), grey(242), tail));
  assert.ok(pixelFault(grey(240), grey(243), tail));
});

test('angleOf reads the turn of a computed transform', () => {
  assert.equal(angleOf('none'), 0);
  assert.equal(angleOf('matrix(0, 1, -1, 0, 0, 0)'), 90);
  assert.equal(angleOf('matrix(0, -1, 1, 0, 0, 0)'), 270);
  assert.ok(Number.isNaN(angleOf('matrix3d(1, 0, 0, 0)')));
});

test('angleApart is the shorter way round', () => {
  assert.equal(angleApart(0, 360), 0);
  assert.equal(angleApart(359, 1), 2);
  assert.equal(angleApart(45, 315), 90);
});

test('fixedPoint is the pivot of the turn between two screen matrices', () => {
  // A quarter turn about (10, 20), of an element placed at (3, 4).
  const [x, y] = fixedPoint([1, 0, 0, 1, 3, 4], [0, 1, -1, 0, 26, 13]);
  assert.ok(Math.abs(x - 10) < 1e-9 && Math.abs(y - 20) < 1e-9, `${x} ${y}`);
  assert.equal(fixedPoint([1, 0, 0, 1, 3, 4], [1, 0, 0, 1, 3, 4]), undefined);
});
