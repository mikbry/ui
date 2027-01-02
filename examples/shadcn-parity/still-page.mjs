// What a page under comparison takes from the outside world, held the same in every run.
// A script of this file runs before the page's own, in all three panes alike.

/**
 * The day that every page under comparison has, at noon in the browser's own time zone.
 * Calendar and Date Picker draw the current day and what follows from it.
 */
export const DAY = [2027, 1, 1];

// The time goes on from there: code that waits for some time to pass must see it pass.
// A page that asks for a given date gets that date.
const DAY_SCRIPT = `{
  const Real = Date, began = Real.now(), noon = new Real(${DAY[0]}, ${DAY[1] - 1}, ${DAY[2]}, 12).getTime();
  const now = () => noon + Real.now() - began;
  const Still = new Proxy(Real, {
    construct: (real, args, target) => Reflect.construct(real, args.length ? args : [now()], target),
    apply: () => new Real(now()).toString(),
    get: (real, name, self) => name === 'now' ? now : Reflect.get(real, name, self),
  });
  Real.prototype.constructor = Still;
  window.Date = Still;
}`;

/** The delay after which the Carousel example with autoplay moves on, in every pane. */
export const AUTOPLAY_MS = 2000;

// Its slide would otherwise depend on how long the pane took to read. The timer is still
// given out, so that the page can clear it; only its turn never comes. That a Carousel
// plays by itself is held by verify-carousel.mjs, which does not use this script.
const NO_AUTOPLAY_SCRIPT = `for (const name of ['setTimeout', 'setInterval']) {
  const set = window[name].bind(window);
  window[name] = (run, ms, ...args) => set(ms === ${AUTOPLAY_MS} ? () => {} : run, ms, ...args);
}`;

/** The scripts for the page of `component`. */
export const stillScripts = component => component === 'carousel' ? [DAY_SCRIPT, NO_AUTOPLAY_SCRIPT] : [DAY_SCRIPT];
