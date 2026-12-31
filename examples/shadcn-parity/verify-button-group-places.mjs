// Where each segment of a Button Group stands, and its text and icon, in the
// DOM and on the canvas against the reference. The measured data holds a
// segment's size only, so the places are read here: on the specimens (every
// position, both orientations) and on the groups of the Button example.
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_STILL } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';
import { roles } from './button-cells.mjs';
import viewerRows from './viewer-button-rows.json' with { type: 'json' };

const PLACE = 0.1;
const origin = `http://127.0.0.1:${port}`;
const specimens = 'button-specimens&specimens=data-specimen-position';

const PAGES = [
  {
    name: 'specimens',
    reference: lang => `viewer-reference/index.html?component=button-specimens&theme=light&lang=${lang}`,
    ours: (page, lang) => `${page}?component=${specimens}&theme=light&lang=${lang}`,
    root: '[data-specimen-position]',
    height: 6400,
  },
  {
    name: 'example',
    reference: lang => `viewer-reference/index.html?component=button&theme=light&lang=${lang}`,
    ours: (page, lang) => `${page}?component=button&theme=light&lang=${lang}`,
    root: '[data-example="button-group"], .sample-id-button-group, .button-sample-button-group',
    height: 2400,
    // The canvas has no element for a row: the rows stand in this order.
    row: (() => {
      const at = viewerRows.findIndex(row => row.id === 'button-group');
      const top = viewerRows.slice(0, at).reduce((sum, row) => sum + row.height, 0);
      return [top, top + viewerRows[at].height];
    })(),
  },
];

// Runs in the page: the segments of each root, with what each one shows.
const read = root => [...document.querySelectorAll(root)].map(block => {
  const top = block.getBoundingClientRect().y;
  const box = ({ left, right, top: y, bottom }) => ({ left, right, top: y - top, bottom: bottom - top });
  return [...block.querySelectorAll('[data-slot=button-group] button')].map(button => {
    const texts = [...button.childNodes].flatMap(node => node.nodeType === Node.TEXT_NODE ? [node] : [...node.childNodes])
      .filter(node => node.nodeType === Node.TEXT_NODE && node.textContent.trim());
    const text = texts.length === 1 ? (() => {
      const range = document.createRange();
      range.selectNodeContents(texts[0]);
      // Its line box, as the canvas has it: in the middle of what the
      // borders leave.
      const { left, right } = range.getBoundingClientRect();
      const { lineHeight, borderTopWidth, borderBottomWidth } = getComputedStyle(button);
      const frame = button.getBoundingClientRect();
      const height = parseFloat(lineHeight);
      const [above, below] = [parseFloat(borderTopWidth), parseFloat(borderBottomWidth)];
      const y = frame.top + above + (frame.height - above - below - height) / 2;
      return box({ left, right, top: y, bottom: y + height });
    })() : null;
    const marks = [...button.querySelectorAll('svg > *')].map(mark => mark.getBoundingClientRect());
    const icon = marks.length ? box({
      left: Math.min(...marks.map(m => m.left)), right: Math.max(...marks.map(m => m.right)),
      top: Math.min(...marks.map(m => m.top)), bottom: Math.max(...marks.map(m => m.bottom)),
    }) : null;
    return { segment: box(button.getBoundingClientRect()), text, icon };
  });
});

async function open(url, height, ready, then) {
  let found;
  await withPage(`${origin}/${url}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height, deviceScaleFactor: 1, mobile: false });
    for (const end = Date.now() + 90000; !(await evaluate(cdp, ready).catch(() => false)); await delay(100)) {
      if (Date.now() > end) throw new Error(`${url}: not ready`);
    }
    await evaluate(cdp, `document.fonts.ready.then(() => new Promise(done => setTimeout(done, 500)))`, { awaitPromise: true });
    found = await then(cdp);
  }, { coldStart: true });
  return found;
}

const readDom = (url, page) => open(url, page.height, `!!document.querySelector('${page.root.split(',')[0]} button, ${page.root.split(', ').at(-1)} button')`,
  cdp => evaluate(cdp, `(${read})(${JSON.stringify(page.root)})`));

const union = rects => {
  const [x, y] = [0, 1].map(i => Math.min(...rects.map(rect => rect[i])));
  const [right, bottom] = [0, 1].map(i => Math.max(...rects.map(rect => rect[i] + rect[i + 2])));
  return [x, y, right - x, bottom - y];
};

// The canvas reports its Buttons: they are split as the reference's are.
const readCanvas = (url, page, counts) => open(url, page.height, `document.documentElement.dataset.smoke === 'pass'`, async cdp => {
  await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
  const [buttons, texts, x, y] = await evaluate(cdp, `(async () => {
    const api = ${CANVAS_API};
    const at = document.querySelector('canvas').getBoundingClientRect();
    return [JSON.parse(api.debug_buttons()), JSON.parse(api.debug_texts()), at.x, at.y];
  })()`, { awaitPromise: true });
  const [from, to] = page.row ?? [-Infinity, Infinity];
  const shown = buttons.filter(({ box }) => box[1] >= from && box[1] < to);
  if (shown.length !== counts.reduce((a, b) => a + b, 0)) throw new Error(`${url}: ${shown.length} Buttons for ${counts}`);
  return counts.map(count => {
    const group = shown.splice(0, count);
    const top = page.row ? from : Math.min(...group.map(({ box }) => box[1]));
    const place = ([left, at, width, height]) => ({ left: x + left, right: x + left + width, top: at - top, bottom: at + height - top });
    return group.map(button => {
      const [left, at, width, height] = button.box;
      const inside = texts.filter(t => t.text && t.x + t.width / 2 > left && t.x + t.width / 2 < left + width
        && t.y + t.height / 2 > at && t.y + t.height / 2 < at + height);
      const marks = roles(button).marks.map(mark => mark.rect);
      const text = inside.length === 1 ? place([inside[0].x, inside[0].y, inside[0].width, inside[0].height]) : null;
      return { segment: place(button.box), text, icon: marks.length ? place(union(marks)) : null };
    });
  });
});

const faults = [];
let compared = 0;
function compare(at, reference, ours) {
  if (ours.length !== reference.length) return faults.push(`${at}: ${ours.length} groups for ${reference.length}`);
  reference.forEach((group, g) => {
    // The reference's order is the document's; the canvas's is top to bottom.
    group.forEach((theirs, i) => {
      const found = ours[g][i];
      for (const part of ['segment', 'text', 'icon']) {
        if (!theirs[part] && !found?.[part]) continue;
        if (!theirs[part] || !found?.[part]) {
          faults.push(`${at} group ${g} segment ${i} ${part}: ${theirs[part] ? 'missing' : 'not in the reference'}`);
          continue;
        }
        // A canvas snaps an icon to whole pixels, down the page.
        for (const side of ['left', 'right', 'top', 'bottom']) {
          compared++;
          const within = part === 'icon' && (side === 'top' || side === 'bottom') ? 0.5 : PLACE;
          if (!(Math.abs(theirs[part][side] - found[part][side]) <= within + 1e-6)) {
            faults.push(`${at} group ${g} segment ${i} ${part} ${side}: ${theirs[part][side].toFixed(2)} expected, ${found[part][side].toFixed(2)}`);
          }
        }
      }
    });
  });
}

try {
  for (const page of PAGES) {
    for (const lang of ['en', 'ar']) {
      const reference = await readDom(page.reference(lang), page);
      if (!reference.flat().length) throw new Error(`${page.name} ${lang}: no segment on the reference`);
      const counts = reference.map(group => group.length);
      compare(`${page.name} ${lang} dom`, reference, await readDom(page.ours('mikui.html', lang), page));
      compare(`${page.name} ${lang} webgpu`, reference, await readCanvas(page.ours('webgpu.html', lang), page, counts));
    }
  }
} finally {
  closeServer();
}
console.log(faults.join('\n'));
console.log(`Button Group places: ${compared} edges compared, ${faults.length} faults.`);
process.exitCode = faults.length ? 1 : 0;
