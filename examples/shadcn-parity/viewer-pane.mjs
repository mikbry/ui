// Only the interactive viewer opts in. The original, unfiltered fixture
// remains the input to the capture, style and browser regression scripts.
export function preparePane(id, content) {
  document.documentElement.dataset.component = id;
  const params = new URLSearchParams(location.search);
  const dir = params.get('dir');
  if (dir === 'rtl' || dir === 'ltr') document.documentElement.dir = dir;
  // #1303: show only these examples (ids separated by commas).
  if (params.has('rows')) document.documentElement.dataset.rows = params.get('rows');
  document.querySelector('#result').hidden = true;
  content.setAttribute('data-viewer-content', '');
  if (id === 'button') document.body.style.padding = '0';
}

// A face loads only once text that needs it is laid out, such as that of a
// panel when it opens. Pages ask for all of them before they draw, so that no
// text appears late or is measured too early.
export function loadFonts() {
  return Promise.all([['Lato', 'a'], ['Noto Sans Arabic', 'ع'], ['Noto Sans Hebrew', 'א']].flatMap(([family, letter]) =>
    [400, 500, 700].map(weight => document.fonts.load(`${weight} 14px "${family}"`, letter))));
}

export function previewGap(id, reason) {
  const panel = document.createElement('p');
  panel.setAttribute('role', 'status');
  panel.setAttribute('data-viewer-content', '');
  panel.dataset.gap = id;
  panel.style.cssText = 'padding:20px; color:var(--muted-foreground); overflow-wrap:anywhere';
  panel.textContent = reason;
  document.body.replaceChildren(panel);
  document.body.style.visibility = '';
  document.documentElement.dataset.smoke = 'gap';
}

// The upstream index also lists components with no standalone Mik/ui fixture.
const noFixture = new Set([
  'tooltip', 'trace',
]);

const hostOnly = new Map([
  ['toast', 'The native preview uses a host-managed toast stack and clock.'],
]);

// Pages with a DOM host but no browser canvas host.
const noCanvasHost = new Map([
  ['resizable', 'The browser canvas host has no Resizable mount, so this pane has no split panels.'],
  ['sheet', 'The browser canvas host has no Sheet mount, so this pane has no Sheet examples.'],
  ['sidebar', 'The browser canvas host has no Sidebar mount, so this pane has no Sidebar.'],
]);

export { noCanvasHost };

export function prepareMikui(id, canvas) {
  preparePane(id, canvas ?? document.body);
  if (noFixture.has(id)) {
    previewGap(id, 'There is no standalone Mik/ui preview for ' + id.replaceAll('-', ' ') + ' yet.');
    return false;
  }
  const reason = hostOnly.get(id) ?? (canvas && noCanvasHost.get(id));
  if (!reason) return true;
  previewGap(id, reason + ' This preview is not wired into the browser viewer yet.');
  return false;
}

// Reuse the pinned markup after its existing setup has installed the
// Scroll Area observer and mounted the React Checkbox controls.
export function isolateReference(id) {
  const selector = new Map([
    ['card', '.parity-card'],
    ['input', '.parity-input-row'],
    ['scroll-area', '.parity-scroll'],
    ['badge', '.parity-badge-row'],
    ['slider', '.parity-slider-row'],
    ['switch', '.parity-toggle-row'],
    ['toggle-group', '.parity-toggle-group-row'],
    ['checkbox', '#checkbox-reference'],
    ['input-group', '.parity-input-groups'],
  ]).get(id);
  if (!selector) {
    previewGap(id, 'The pinned reference has no ' + id.replaceAll('-', ' ') + ' example yet. Use the documentation link above to view it upstream.');
    return;
  }
  const row = document.querySelector(selector);
  if (!row) throw new Error('Missing reference row ' + selector);
  document.body.replaceChildren(row);
  document.body.style.visibility = '';
  window.scrollTo(0, 0);
}

// The reference documents can link to headings outside their examples.
// Supply those fragment targets at the same row boundaries in each pane.
export async function installRowAnchors(component, canvas) {
  if (component !== 'marker') return;
  const rows = await (await fetch('./viewer-' + component + '-rows.json')).json();
  let top = 0;
  for (const {id, anchor, height} of rows) {
    if (anchor) {
      if (canvas) {
        const target = document.createElement('span');
        target.id = anchor;
        target.style.position = 'absolute';
        target.style.top = canvas.offsetTop + top + 'px';
        target.setAttribute('aria-hidden', 'true');
        canvas.before(target);
      } else {
        document.querySelector('[data-example="' + CSS.escape(id) + '"]').id = anchor;
      }
    }
    top += height;
  }
}

// A canvas repaint walks the whole tree. Run only while animated paint (a
// loading row, a shimmer, a pulse) is visible, even inside the comparison's
// scrolling iframe.
export async function animatePaint(canvas, component, setTime) {
  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  let last = 0;
  let frame;
  let visible = false;
  function tick(now) {
    if (now - last >= 1000 / 30) {
      // Each animation takes its own cycle from the running time.
      setTime(now / 1000);
      last = now;
    }
    frame = requestAnimationFrame(tick);
  }
  function update() {
    cancelAnimationFrame(frame);
    if (motion.matches) setTime(undefined);
    if (visible && !motion.matches) frame = requestAnimationFrame(tick);
  }
  motion.addEventListener('change', update);
  const observer = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    update();
  });
  if (!['button', 'input-group'].includes(component)) return observer.observe(canvas);
  const rows = await (await fetch('./viewer-' + component + '-rows.json')).json();
  const top = rows.slice(0, rows.findIndex(row => row.id === 'spinner'))
    .reduce((n, row) => n + row.height, 0);
  // Both Spinner and RTL contain loading buttons.
  const region = document.createElement('div');
  region.style.cssText = 'position:absolute;pointer-events:none;inset: ' + top + 'px 0 0';
  document.body.append(region);
  observer.observe(region);
}
