// #1214: the pure half of capture-matrix.mjs — the request list, the reports
// and the tables. No browser, build or filesystem.
import { MATRIX_FAMILIES } from './parity-targets.mjs';
import { CORNERS } from './matrix-metrics.mjs';

export const SOURCES = ['reference', 'web', 'graphics'];
/** The page that renders each browser source. */
export const SOURCE_PAGE = { reference: 'shadcn', web: 'mikui' };
export const THEMES = ['light', 'dark'];
export const VIEWPORT_WIDTH = 1280;
export const FONT_FILES = { 400: 'Lato-Regular.ttf', 500: 'Lato-Medium.ttf', 700: 'Lato-Bold.ttf' };

/** One entry per image: the request every source must satisfy. */
export function matrixRequests(fontDigests, families = MATRIX_FAMILIES) {
  return Object.entries(families).flatMap(([family, entry]) => Object.keys(entry.focus).flatMap((state) => THEMES.flatMap((theme) => SOURCES.map((source) => ({
    family,
    state,
    theme,
    source,
    direction: 'ltr',
    width: VIEWPORT_WIDTH,
    height: entry.height,
    scale: 1,
    string: entry.string,
    font: { family: 'Lato', digests: fontDigests, files: FONT_FILES },
  })))));
}

export const imageName = (r) => `${r.family}-${r.state}-${r.theme}-${r.source}.png`;

const cornerShort = { topLeft: 'tl', topRight: 'tr', bottomRight: 'br', bottomLeft: 'bl' };
const signed = (v) => (v > 0 ? `+${v}` : `${v}`);

/** `metrics.md`: one row per family/state/theme; every missing value points to its reason. */
export function metricsTable(rows) {
  const reasons = [];
  const note = (reason) => {
    if (!reasons.includes(reason)) reasons.push(reason);
    return `n/a [${reasons.indexOf(reason) + 1}]`;
  };
  const by = new Map();
  for (const row of rows) {
    const key = `${row.family} | ${row.state} | ${row.theme}`;
    by.set(key, { ...by.get(key), [row.source]: row });
  }
  const ink = (row, source) => {
    if (row.ink.reason !== undefined) return note(row.ink.reason);
    if (source === 'reference') return `${row.ink.value}`;
    return `${row.ink.value} (${row.ink.ratio ?? note(row.ink.ratioReason)})`;
  };
  const corners = (row, source) => CORNERS.map((corner) => {
    const c = row.corners[corner];
    const name = `${cornerShort[corner]}${c.contour === 'inner' ? '*' : ''}`;
    if (c.reason !== undefined) return `${name} ${note(c.reason)}`;
    if (source === 'reference') return `${name} ${c.sum}`;
    return `${name} ${c.difference === undefined ? `${c.sum} (${note(c.differenceReason)})` : signed(c.difference)}`;
  }).join(', ');
  const lines = [
    '# Capture matrix metrics',
    '',
    'Ink: fully covered pixels of the text line; in brackets, the ratio to the reference.',
    'Corners: sum of the per-row insets in px (reference), and the difference from it (web, graphics).',
    'A corner marked * is measured on the inner contour of the border, in all three sources.',
    '',
    '| Family | State | Theme | Ink: reference | Ink: web | Ink: graphics | Corners: reference | Corners: web | Corners: graphics |',
    '|---|---|---|---|---|---|---|---|---|',
    ...[...by].map(([key, row]) => `| ${key} | ${SOURCES.map((s) => ink(row[s], s)).join(' | ')} | ${SOURCES.map((s) => corners(row[s], s)).join(' | ')} |`),
    '',
    ...reasons.map((reason, i) => `${i + 1}. ${reason}`),
  ];
  return `${lines.join('\n')}\n`;
}

/** The contact sheet of one family: rows are state/theme, columns are sources, all at 1:1. */
export function contactSheetHtml({ family, rows, width, height }) {
  const cell = (src) => `<td><div style="width:${width}px;height:${height}px;overflow:hidden"><img src="${src}" style="display:block"></div></td>`;
  return `<table style="border-collapse:collapse;background:#c0392b;font:600 14px sans-serif;color:#fff" border="0" cellspacing="0">
<tr><th style="padding:6px">${family}</th>${SOURCES.map((s) => `<th style="padding:6px">${s}</th>`).join('')}</tr>
${rows.map((row) => `<tr><th style="padding:6px;border-top:4px solid #c0392b">${row.state}<br>${row.theme}</th>${SOURCES.map((s) => cell(row.images[s]).replace('<td>', '<td style="border:2px solid #c0392b;padding:0">')).join('')}</tr>`).join('\n')}
</table>`;
}

/**
 * Removes private strings from a text before it is written to any output.
 * Paths are replaced wherever they occur; `names` (user and machine) only as
 * whole words, so a short name never rewrites a longer word that contains it.
 */
export function redact(text, paths, names = []) {
  const longestFirst = (list) => list.filter(([secret]) => secret && secret.length > 1).sort(([a], [b]) => b.length - a.length);
  const plain = longestFirst(paths).reduce((out, [secret, replacement]) => out.split(secret).join(replacement), String(text));
  return longestFirst(names).reduce((out, [name, replacement]) => out.replace(new RegExp(`(?<![A-Za-z0-9_])${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![A-Za-z0-9_])`, 'g'), () => replacement), plain);
}
