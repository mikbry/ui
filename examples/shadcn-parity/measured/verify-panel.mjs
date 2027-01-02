// The part of verify.mjs for a component that opens a panel, in DOM: every
// stored cell on our specimens page, the panel's motion, and the positions of
// the open panel against `<name>.json` of positions.mjs.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { evaluate, withPage } from '../measure-input-text.mjs';
import { canvasCells, canvasPositions } from './verify-panel-canvas.mjs';
import { act, boxes, close, drive, expand, fill, matches, open, pages, STATES } from './measure.mjs';

// How far a box of a panel or of its trigger may be from the reference's.
const PLACE = 0.05;
// For the positions of one direction.
const BROWSERS = 3;
const PAGE = 'document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))';
// Without what draws nothing, which the data keeps and no rule says.
function painted(spec, cell) {
  if (!spec.unpainted) return cell;
  const idle = property => {
    const border = /^(border-.+)-color$/.exec(property);
    if (border) return cell.style[`${border[1]}-width`] === '0px';
    return /^outline-(color|width|offset)$/.test(property) && cell.style['outline-style'] === 'none';
  };
  const said = new Set([...cell.differs, ...cell.target]);
  // Marked as no style of the part's own, so that it is not compared.
  return { ...cell, style: Object.fromEntries(Object.entries(cell.style)
    .map(([p, value]) => [p, said.has(p) || !idle(p) ? value : { result: value }])) };
}
// The browser has run what moves and what waits for a frame.
const SETTLED = 'Promise.all(document.getAnimations().map(a => a.finished.catch(() => {})))'
  + '.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))';
const settle = cdp => evaluate(cdp, SETTLED, { awaitPromise: true });

// Runs in the page: while held, an animation waits at its start.
function hold() {
  const sheet = document.head.appendChild(document.createElement('style'));
  sheet.setAttribute('data-hold', '');
  sheet.textContent = '*, *::before, *::after { animation-play-state: paused !important; }';
}

// Runs in the page: what animates the panel, then runs it to its end. `expected`
// are the reference's animations, whose opacity and transform are compared with
// what ours computes at each of their offsets.
function caught(selector, leaving, expected) {
  const read = done => {
    if (leaving) {
      document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    }
    const found = [...document.querySelectorAll(selector)].flatMap(element => element.getAnimations())
      .filter(a => !(a instanceof CSSTransition));
    const timing = found.map(a => {
      const { duration, iterations, delay, direction } = a.effect.getTiming();
      return { duration, delay, iterations, direction, frames: a.effect.getKeyframes().map(k => [k.computedOffset, k.easing]) };
    });
    const values = found.flatMap((a, i) => {
      const { duration } = a.effect.getTiming();
      // So that the last frame holds at the end.
      a.effect.updateTiming({ fill: 'both' });
      return (expected[i]?.keyframes ?? []).flatMap(({ offset, properties }) => {
        a.currentTime = offset * duration;
        const style = getComputedStyle(a.effect.target);
        return ['opacity', 'transform'].filter(name => name in properties).map(name => {
          const wanted = properties[name].own ?? properties[name];
          const numbers = text => name === 'opacity' ? [Number(text)]
            : Array.from(new DOMMatrixReadOnly(text === 'none' ? undefined : text).toFloat64Array());
          const theirs = numbers(wanted);
          const same = numbers(style[name]).every((number, at) => Math.abs(number - theirs[at]) <= 1e-3);
          return { offset, name, same, wanted, found: style[name] };
        });
      });
    });
    for (const a of found) a.finish();
    document.querySelector('style[data-hold]')?.remove();
    done({ timing, values });
  };
  // An opening panel is there a frame or two after the press.
  return new Promise(done => leaving ? read(done)
    : requestAnimationFrame(() => requestAnimationFrame(() => read(done))));
}

async function load(cdp, url) {
  await cdp.send('Page.navigate', { url: 'about:blank' });
  await cdp.send('Page.navigate', { url });
  for (let attempt = 0; ; attempt++) {
    if (await evaluate(cdp, `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke === 'pass'`)) break;
    if (attempt === 400) throw new Error(`${url} did not load`);
    await new Promise(done => setTimeout(done, 25));
  }
  await evaluate(cdp, PAGE, { awaitPromise: true });
}

async function prepare(cdp) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
  await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] });
  await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
  await cdp.send('DOM.enable');
}

// One theme and direction. Returns the cells it compared.
async function cellsOf(tools, data, page) {
  const { spec, origin, system, inPage, readParts, readBare, compareStyle, compareTiming, differ, count } = tools;
  const address = fill(system.url, { component: spec.page ?? data.component, ...page.query });
  const url = `${origin}/mikui.html${new URL(address, origin).search}`;
  const parts = Object.entries(spec.parts).map(([id, part]) => ({
    id, when: part.when, motion: part.motion, selector: part.ours ?? part.selector, cells: new Map(expand(data.parts[id])),
  }));
  const placed = template => fill(template, { specimen: spec.specimen });
  const visited = new Set();
  await withPage(url, async cdp => {
    await prepare(cdp);
    await load(cdp, url);
    // The sides our list cannot be asked for are not on the page.
    const skipped = axis => Object.entries(spec.verify.skip ?? {}).some(([name, values]) => values.includes(axis[name]));
    const reachable = axis => page.cells.some(c => c.axis === axis && !c.unreachable);
    const instances = page.axes.filter(axis => reachable(axis) && !skipped(axis)).map(axis => ({
      axis,
      pointer: fill(placed(spec.drive?.pointer ?? ''), axis),
      focus: fill(placed(spec.drive?.focus ?? ''), axis),
      opening: spec.open && matches(spec.open.when, axis) ? {
        press: fill(placed(spec.open.press), axis), panel: fill(placed(spec.open.panel), axis), park: spec.open.park,
      } : null,
      list: parts.filter(part => matches(part.when, axis))
        .map(part => ({ part, selector: fill(placed(part.selector), axis), pseudo: null })),
    }));
    // A list opens above its trigger only where there is no room below.
    const low = spec.verify.nearLowerEdge;
    const lowered = axis => !!low && Object.entries(low).every(([name, value]) => axis[name] === value);
    for (const instance of instances.filter(instance => lowered(instance.axis))) {
      await evaluate(cdp, inPage(press => {
        const box = document.querySelector(press).parentElement.parentElement;
        Object.assign(box.style, { position: 'fixed', left: '48px', bottom: '8px' });
      }, instance.opening.press));
    }
    const sided = async instance => {
      if (!lowered(instance.axis)) return;
      const side = await evaluate(cdp, `document.querySelector(${JSON.stringify(instance.opening.panel)}).dataset.side`);
      if (side !== instance.axis.side) {
        differ({ component: data.component, part: '', cell: `side=${instance.axis.side}` }, 'dom', 'side of the panel', instance.axis.side, side);
      }
    };
    const opened = async (instance, job) => {
      await open(cdp, evaluate, instance.opening);
      await settle(cdp);
      await sided(instance);
      await job();
      await close(cdp, evaluate, instance.opening);
    };
    for (const instance of instances) {
      // Our panel is not in a portal: replacing it loses the focus, which
      // the key that closes it needs.
      const read = async () => {
        await evaluate(cdp, 'window.focused = document.activeElement');
        instance.bare = await evaluate(cdp, inPage(readBare, instance.list.map(bare)));
        await evaluate(cdp, 'window.focused.focus({ preventScroll: true })');
      };
      instance.opening ? await opened(instance, read) : await read();
    }
    for (const state of page.states) {
      const cellOf = instance => page.cells.find(c => c.state === state && c.axis === instance.axis);
      const wanted = instances.filter(instance => !cellOf(instance).unreachable);
      const read = async (instance, holds) => {
        const { key } = cellOf(instance);
        const styles = await evaluate(cdp, inPage(readParts, instance.list.map(bare), holds));
        const rects = await boxes(cdp, instance.list.map(bare));
        const mark = spec.highlighted && await evaluate(cdp,
          `${JSON.stringify(instance.list.map(t => t.selector))}.map(s => document.querySelector(s).closest(${JSON.stringify(spec.highlighted)}) !== null)`);
        instance.list.forEach(({ part }, i) => {
          const here = { component: data.component, part: part.id, cell: key };
          const cell = part.cells.get(state === 'pressed' && data.pressed ? key.replace('state=pressed', 'state=hover') : key);
          if (!cell) return differ(here, 'data', 'cell', 'one', 'none');
          visited.add(`${part.id} ${key}`);
          count(data.component);
          compareStyle(here, data, painted(spec, cell), { style: { direction: page.dir } }, { ...styles[i], bare: instance.bare[i] });
          if (!part.motion && styles[i].animations !== cell.animations.length) {
            differ(here, 'dom', 'animations', cell.animations.length, styles[i].animations);
          }
          if (cell.highlighted !== undefined && mark[i] !== cell.highlighted) {
            differ(here, 'dom', 'highlighted', cell.highlighted, mark[i]);
          }
          // A panel that scales is measured at rest.
          for (const [side, value] of Object.entries(cell.box)) {
            const found = side === 'x' || side === 'y' ? rects[i][side] - rects[0][side] : rects[i][side];
            if (!(Math.abs(found - value) <= PLACE)) differ(here, 'dom', `box ${side}`, value, Number(found.toFixed(2)));
          }
        });
      };
      for (const instance of wanted.filter(instance => instance.opening)) {
        const { pointer, opening: { panel } } = instance;
        const marked = state === 'left' ? false : STATES[state].hover || STATES[state].focus ? true : null;
        await opened(instance, async () => {
          await act(cdp, evaluate, state, pointer, spec.highlighted);
          await settle(cdp);
          await read(instance, [[panel, '*', true], ...marked === null ? [] : [[pointer, spec.highlighted, marked]]]);
        });
      }
      const closed = wanted.filter(instance => !instance.opening);
      if (closed.length) {
        const missed = await drive(cdp, evaluate, state, closed, read);
        for (const instance of missed) differ({ component: data.component, part: '', cell: cellOf(instance).key }, 'dom', 'state', 'reached', 'never reached');
      }
    }
    // The panel's way in and out.
    for (const instance of instances.filter(instance => instance.opening && page.states.includes('rest'))) {
      for (const [i, { part, selector }] of instance.list.entries()) {
        if (!part.motion) continue;
        const { key } = page.cells.find(c => c.state === 'rest' && c.axis === instance.axis);
        const cell = part.cells.get(key);
        const here = { component: data.component, part: part.id, cell: key };
        const compare = (phase, ours) => {
          const at = { ...here, cell: `${key} ${phase}` };
          compareTiming(at, { animations: cell[phase] }, ours);
          for (const { offset, name, same, wanted, found } of ours.values) {
            if (!same) differ(at, 'dom', `${name} at ${offset}`, wanted, found);
          }
        };
        await evaluate(cdp, inPage(hold));
        await open(cdp, evaluate, instance.opening);
        compare('enter', await evaluate(cdp, inPage(caught, selector, false, cell.enter), { awaitPromise: true }));
        await settle(cdp);
        await sided(instance);
        await evaluate(cdp, inPage(hold));
        // The key and the reading in one go: a panel whose closing never runs
        // is removed a moment later.
        compare('leave', await evaluate(cdp, inPage(caught, selector, true, cell.leave), { awaitPromise: true }));
        await settle(cdp);
      }
    }
  });
  return visited;
}
const bare = ({ selector, pseudo }) => ({ selector, pseudo });

// Every case of the file of positions, in a few browsers side by side for each
// direction. `placed` names the page, what picks a case there and the boxes.
async function positions(tools, component, placed, folder) {
  const { origin, system, inPage, differ } = tools;
  const { places, cases } = JSON.parse(readFileSync(join(folder, `${placed.cases}.json`), 'utf8'));
  const { panel, list, selectors } = placed;
  let compared = 0;
  const address = (one, dir) => {
    const reference = fill(system.url, { component: placed.page, ...system.themes.light, ...system.directions[dir] });
    const url = new URL(`mikui.html${new URL(reference, origin).search}`, origin);
    for (const key of placed.query) url.searchParams.set(key, one[key]);
    return url.href;
  };
  const shares = Object.keys(system.directions).flatMap(dir =>
    Array.from({ length: BROWSERS }, (_, at) => ({ dir, at })));
  await Promise.all(shares.map(async ({ dir, at }) => {
    const mine = cases.filter(one => one.dir === dir).filter((_, i) => i % BROWSERS === at);
    await withPage(address(mine[0], dir), async cdp => {
      await prepare(cdp);
      for (const one of mine) {
        const url = address(one, dir);
        await load(cdp, url);
        await evaluate(cdp, `Object.assign(document.querySelector('[data-placed]').style, ${JSON.stringify(places[one.place])})`);
        await evaluate(cdp, PAGE, { awaitPromise: true });
        await open(cdp, evaluate, { press: selectors.trigger, panel: selectors.panel });
        await settle(cdp);
        const found = await evaluate(cdp, inPage((selectors, panel, list) => ({
          ...Object.fromEntries(Object.entries(selectors).map(([name, selector]) => {
            const box = document.querySelector(selector)?.getBoundingClientRect();
            return [name, box ? { x: box.x, y: box.y, width: box.width, height: box.height } : null];
          })),
          scroll: {
            panel: document.querySelector(panel).scrollTop,
            list: document.querySelector(`${panel} ${list}`).scrollTop,
          },
          side: document.querySelector(panel).dataset.side,
        }), selectors, panel, list));
        const here = {
          component, part: 'positions',
          cell: `dir=${dir},${placed.query.map(key => `${key}=${one[key]}`).join(',')},place=${one.place}`,
        };
        for (const part of Object.keys(selectors)) {
          if (!one[part] || !found[part]) {
            if (!!one[part] !== !!found[part]) differ(here, 'dom', part, !!one[part], !!found[part]);
            continue;
          }
          for (const [side, value] of Object.entries(one[part])) {
            if (!(Math.abs(found[part][side] - value) <= PLACE)) {
              differ(here, 'dom', `${part} ${side}`, value, Number(found[part][side].toFixed(2)));
            }
          }
        }
        for (const [box, value] of Object.entries(one.scroll)) {
          if (!(Math.abs(found.scroll[box] - value) <= 1)) differ(here, 'dom', `scroll of the ${box}`, value, found.scroll[box]);
        }
        if (found.side !== one.side) differ(here, 'dom', 'side', one.side, found.side);
        compared++;
      }
    });
  }));
  console.log(`${component}: compared ${compared} of ${cases.length} positions of the open panel in DOM`);
}

export async function verifyPanel(tools, data, list, folder, pooled) {
  const { system, spec } = tools;
  let compared = 0;
  const tally = { ...tools, count: () => compared++ };
  const webgpu = spec.verify.renderers.includes('webgpu');
  const first = list.some(page => page.theme === Object.keys(system.themes)[0]
    && page.dir === Object.keys(system.directions)[0]);
  await Promise.all([
    // A browser for each state of each theme and direction.
    ...list.map(async page => {
      const read = await Promise.all(page.states.map(state =>
        pooled(() => cellsOf(tally, data, { ...page, states: [state] }))));
      tools.progress(data, page, 'DOM');
      const visited = new Set(read.flatMap(set => [...set]));
      for (const id of Object.keys(spec.parts)) {
        for (const key of new Map(expand(data.parts[id])).keys()) {
          const values = Object.fromEntries(key.split(',').map(pair => pair.split('=')));
          const skipped = Object.entries(spec.verify.skip ?? {}).some(([name, wrong]) => wrong.includes(values[name]));
          if (values.theme === page.theme && values.dir === page.dir && !skipped && !visited.has(`${id} ${key}`)) {
            tools.differ({ component: data.component, part: id, cell: key }, 'data', 'comparisons', 'some', 'none');
          }
        }
      }
    }),
    // Positions do not depend on the theme: once, with the first page.
    ...(spec.verify.positions && first ? [pooled(() => positions(tools, data.component, spec.verify.positions, folder))] : []),
    ...(webgpu && spec.verify.positions && first
      ? [pooled(() => canvasPositions(tools, data.component, spec.verify.positions, spec.verify.canvas, folder))] : []),
  ]);
  // The cells of a list, whose parts are no controls, are compared apart.
  if (webgpu && !spec.verify.shapes && spec.parts[`${data.component}/panel`]) {
    const read = await Promise.all(list.map(page => pooled(() => canvasCells(tools, data, page))));
    const visited = new Set(read.flatMap(one => [...one.visited]));
    for (const id of Object.keys(spec.parts)) {
      for (const key of new Map(expand(data.parts[id])).keys()) {
        const values = Object.fromEntries(key.split(',').map(pair => pair.split('=')));
        if (list.some(page => page.theme === values.theme && page.dir === values.dir) && !visited.has(`${id} ${key}`)) {
          tools.differ({ component: data.component, part: id, cell: key }, 'webgpu', 'comparisons', 'some', 'none');
        }
      }
    }
    const largest = {};
    for (const { tally } of read) {
      for (const [name, value] of Object.entries(tally.largest)) largest[name] = Math.max(largest[name] ?? 0, value);
    }
    const sum = what => read.reduce((total, { tally }) => total + tally[what], 0);
    console.log(`${data.component}: compared ${visited.size} part states in WebGPU, in ${sum('reads')} reads with ${sum('pixels')} pixels; `
      + `largest pixel difference of 255: ${Object.entries(largest).map(([name, value]) => `${name} ${value}`).join(', ')}`);
  }
  console.log(`${data.component}: compared ${compared} part states in DOM`
    + `${spec.verify.skip ? `; not on the page: ${JSON.stringify(spec.verify.skip)}` : ''}`);
  if (!webgpu) console.log(`not verified: ${data.component} in WebGPU`);
}
