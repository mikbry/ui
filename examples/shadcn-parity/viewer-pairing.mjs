// Finding the same control in another pane, without a browser.

export const centre = c => ({ x: c.x + c.width / 2, y: c.y + c.height / 2 });
export const contains = (box, p) => p.x >= box.x && p.x < box.x + box.width && p.y >= box.y && p.y < box.y + box.height;
export const squash = text => String(text).replace(/\s+/g, '');
// A box much larger than the reference's control is a container, not that control.
const near = (c, control) => c.width <= 2 * control.width + 16 && c.height <= 2 * control.height + 16;

/** By row + label + index among equal labels, then by place. Never the reference's own position. */
export function findControl(target, pane, controls) {
  const { control, row, index } = target;
  const paneRow = pane.rows.find(r => r.id === row.id);
  if (!paneRow) return null;
  const inRow = controls.filter(c => (pane.canvas ? contains(paneRow, centre(c)) : c.row === row.id));
  const label = squash(control.label);
  let same = label ? inRow.filter(c => squash(c.label) === label) : [];
  if (pane.canvas && same.some(c => ['button', 'input', 'select'].includes(c.kind))) same = same.filter(c => ['button', 'input', 'select'].includes(c.kind));
  if (same[index]) return same[index];
  const at = { x: paneRow.x + centre(control).x - row.x, y: paneRow.y + centre(control).y - row.y };
  if (!pane.canvas) {
    const alike = inRow.filter(c => (c.acts === control.acts || (control.slot && c.slot === control.slot))
      && (Math.hypot(centre(c).x - at.x, centre(c).y - at.y) <= 16 || (contains(c, at) && near(c, control))));
    return alike.sort((a, b) => Math.hypot(centre(a).x - at.x, centre(a).y - at.y) - Math.hypot(centre(b).x - at.x, centre(b).y - at.y))[0] ?? null;
  }
  return inRow.filter(c => contains(c, at) && near(c, control))
    .sort((a, b) => a.width * a.height - b.width * b.height)[0] ?? null;
}

/**
 * The control of `pane` where its box is too unlike for `findControl`, as a radio that is a row with
 * its label: the same one in order among those that act alike in the row, where both have as many.
 */
export function inOrderControl({ row, acts, nth, of }, pane, controls) {
  const paneRow = pane.rows.find(r => r.id === row.id);
  const alike = controls.filter(c => (pane.canvas ? paneRow && contains(paneRow, centre(c)) && c.kind === (acts === 'switch' ? 'toggle' : acts) : c.row === row.id && c.acts === acts));
  return alike.length === of ? alike[nth] : null;
}
