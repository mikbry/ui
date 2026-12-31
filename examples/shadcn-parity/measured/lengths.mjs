// Lengths that follow a variable which a part of the component sets itself:
// the spec's "lengths", from the variable of the reference to the part that
// sets it and the name of ours.

// The two values a variable is read with, to tell what follows it.
export const lengthProbes = [100, 200];

export function checkLengths(spec) {
  for (const [name, { part, web }] of Object.entries(spec.lengths ?? {})) {
    const setter = spec.parts[part];
    if (!setter) throw new Error(`"lengths": ${name} is set by ${part}, which is no part`);
    if (/::[\w-]+$/.test(setter.web) || setter.motion) {
      throw new Error(`"lengths": ${part} cannot set ${name}: it must be an element with rules of its own`);
    }
    if (!web?.startsWith('--')) throw new Error(`"lengths": ${name} needs the name of ours in "web"`);
  }
}

// Runs in the page. The value of each variable at each element, in pixels, or
// null where it is not set. Read through a property that is not inherited.
export function readLengths(targets, names) {
  return targets.map(({ selector }) => {
    const element = find(selector);
    const before = element.getAttribute('style');
    return Object.fromEntries(names.map(name => {
      const set = getComputedStyle(element).getPropertyValue(name).trim();
      if (!set) return [name, null];
      if (!CSS.supports('scroll-margin-top', set)) throw new Error(`${name} at ${selector} is not a length: ${set}`);
      const animations = finish();
      element.style.setProperty('transition', 'none', 'important');
      element.style.setProperty('scroll-margin-top', `var(${name})`, 'important');
      const value = getComputedStyle(element).scrollMarginTop;
      before === null ? element.removeAttribute('style') : element.setAttribute('style', before);
      for (const animation of [...animations, ...finish()]) animation.play();
      return [name, value];
    }));
  });
}

const pixels = value => /^-?[\d.]+(e[+-]?\d+)?px$/.test(value) ? parseFloat(value) : NaN;

// What a value that moves with a variable is: that variable times a factor.
export function multiple(name, value, probed, own, unexplained) {
  if (own === null) throw unexplained(`follows ${name}, which is not set at it`);
  const [low, high] = probed.map(pixels);
  const factor = (high - low) / (lengthProbes[1] - lengthProbes[0]);
  if (!(Math.abs(low - factor * lengthProbes[0]) < 0.02 && Math.abs(pixels(value) - factor * pixels(own)) < 0.02)) {
    throw unexplained(`is not a multiple of ${name}`);
  }
  return { follows: name, factor: Number(factor.toFixed(4)), value };
}

// The variables that the part of `target` sets, with their values. A follower
// must see the value that the part which sets the variable has.
export function ownLengths(spec, target, style, reads) {
  const found = {};
  for (const [name, { part }] of Object.entries(spec.lengths ?? {})) {
    const setter = reads.find(read => read.target.part === part && !read.target.name);
    if (!setter) throw new Error(`${target.selector}: no ${part} beside it, which sets ${name}`);
    const own = reads.find(read => read.target === target).own[name];
    if (target.part === part) {
      if (own === null) throw new Error(`${target.selector} does not set ${name}`);
      found[name] = own;
    }
    const follows = Object.values(style).some(value => value?.follows === name);
    if (follows && !target.name && own !== setter.own[name]) {
      throw new Error(`${target.selector} has ${name} at ${own}, and ${part} sets ${setter.own[name]}`);
    }
  }
  return Object.keys(found).length ? { lengths: found } : {};
}

// A variable that nothing follows is a mistake of the spec.
export function checkFollowed(spec, measured) {
  const cells = [...measured.values()].flatMap(cells => [...cells.values()]);
  const idle = Object.keys(spec.lengths ?? {}).filter(name =>
    !cells.some(cell => Object.values(cell.style).some(value => value?.follows === name)));
  if (idle.length) throw new Error(`in "lengths" but followed by nothing: ${idle.join(', ')}`);
}
