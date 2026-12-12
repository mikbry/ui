// Optional read-only diagnostics for the real phone flow, including device runs.
// Geometry and selection offsets do not establish keyboard/caret visibility.
const events = [];
function sample(label = 'manual') {
  const field = document.querySelector('#pilot');
  const rect = field?.getBoundingClientRect();
  const vv = window.visualViewport;
  return {
    label, time: performance.now(), screen: document.querySelector('#phone-flow')?.dataset.screen,
    backend: document.querySelector('#phone-flow')?.dataset.backend,
    active: document.activeElement?.id || document.activeElement?.tagName,
    layout: {width: innerWidth, height: innerHeight, scrollX, scrollY,
      scrollWidth: document.documentElement.scrollWidth, dpr: devicePixelRatio},
    visual: vv ? {width: vv.width, height: vv.height, offsetLeft: vv.offsetLeft,
      offsetTop: vv.offsetTop, pageLeft: vv.pageLeft, pageTop: vv.pageTop, scale: vv.scale} : null,
    field: field ? {tag: field.tagName, type: field.type, value: field.value,
      start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection,
      rect: {x: rect.x, y: rect.y, width: rect.width, height: rect.height},
      inVisualViewport: !!vv && rect.width > 0 && rect.height > 0
        && rect.left >= vv.offsetLeft && rect.top >= vv.offsetTop
        && rect.right <= vv.offsetLeft + vv.width + 1
        && rect.bottom <= vv.offsetTop + vv.height + 1,
      centerHit: document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2) === field,
    } : null,
  };
}
function record(event) {
  events.push({...sample(`${event.currentTarget === window.visualViewport ? 'visualViewport' : event.currentTarget === window ? 'window' : 'document'}.${event.type}`),
    trusted: event.isTrusted, inputType: event.inputType, isComposing: event.isComposing});
  if (events.length > 500) events.shift();
}
for (const type of ['focusin', 'focusout', 'beforeinput', 'input', 'selectionchange',
  'compositionstart', 'compositionupdate', 'compositionend']) {
  document.addEventListener(type, record, {passive: true});
}
for (const type of ['resize', 'scroll']) {
  window.addEventListener(type, record, {passive: true});
  window.visualViewport?.addEventListener(type, record, {passive: true});
}
window.phoneKeyboard = {sample, events};
