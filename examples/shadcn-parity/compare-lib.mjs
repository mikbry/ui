import { inflateSync } from 'node:zlib';
import { existsSync, mkdirSync, renameSync, statSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
// #406: pure comparison logic for compare-computed-styles.mjs, split out so
// it's testable with `node --test` and no browser/Chrome — see
// compare-computed-styles.test.mjs.

const LENGTH_EPSILON_PX = 0.5;

function parsePx(value) {
  const match = /^(-?[\d.]+)px$/.exec(value);
  return match ? Number.parseFloat(match[1]) : null;
}

/**
 * Splits `str` on every top-level occurrence of `sep` — one outside any
 * `(...)` nesting. Plain `str.split(sep)` breaks on a `box-shadow` layer's
 * own color function, e.g. `rgba(0, 0, 0, 0.05) 0px 1px 2px 0px`: Chrome
 * serializes `rgba()`/`color-mix()` with commas even though `oklab()`/
 * `oklch()` use slashes, so a shadow value can mix both inside one layer.
 */
export function splitTopLevel(str, sep) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < str.length; i += 1) {
    const c = str[i];
    if (c === '(') depth += 1;
    else if (c === ')') depth -= 1;
    else if (c === sep && depth === 0) {
      parts.push(str.slice(start, i));
      start = i + 1;
    }
  }
  parts.push(str.slice(start));
  return parts.map((s) => s.trim());
}

// A box-shadow layer with all four lengths at 0px paints nothing — zero
// offset, zero blur, zero spread — regardless of its color/alpha. Tailwind
// 4's `shadow-*`/`ring-*` utilities always emit the *full* multi-layer
// `box-shadow` (inset-shadow, inset-ring, ring, shadow-color, shadow)
// composite with every unused slot zeroed out like this rather than only
// the layers actually in use (see button.tsx's/input.tsx's own
// `shadow-xs`/`focus-visible:ring-[3px]` utilities, compiled by
// shadcn-source.css's locked Tailwind 4). mikui.css's hand-matched
// recipes only ever write the layer(s) actually in use. Comparing the raw
// strings would flag every shadow-bearing component as a mismatch on
// layer *count* alone, even when the one real layer is identical —
// stripping the inert layers first is what makes this report the same
// "any visual difference is a finding" promise #406 asks for, rather than
// drowning it in Tailwind's own composition noise.
const ZERO_GEOMETRY_LAYER = /\s0px 0px 0px 0px(\s+inset)?$/;

export function normalizeBoxShadow(raw) {
  if (raw === 'none' || raw === '') return 'none';
  const kept = splitTopLevel(raw, ',').filter((layer) => !ZERO_GEOMETRY_LAYER.test(layer));
  return kept.length > 0 ? kept.join(', ') : 'none';
}

/**
 * Two raw `getComputedStyle` string values for the same property/target
 * pair are equal if either they're identical strings, or both resolve to
 * `px` lengths within `LENGTH_EPSILON_PX` of each other. Both pages share
 * the exact same `tokens.css` custom properties (see `<link>` in
 * mikui.html/shadcn.html), so colors resolved from `var(--x)` already
 * serialize byte-identically when both sides actually use the same token —
 * a color mismatch here means one side used a different token, a
 * hardcoded fallback, or (oklch/oklab vs rgb) a different color space
 * entirely, all real findings, not serialization artifacts.
 */
/** A measurement that is absent (never captured, or the page returned nothing). */
export const isMissingValue = (v) => v === undefined || v === null;

export function valuesMatch(a, b) {
  // Two absent values are not "equal": an unmeasured pair must never pass.
  if (isMissingValue(a) || isMissingValue(b)) return false;
  if (a === b) return true;
  const pxA = parsePx(a);
  const pxB = parsePx(b);
  if (pxA !== null && pxB !== null) {
    return Math.abs(pxA - pxB) <= LENGTH_EPSILON_PX;
  }
  return false;
}

/** `border{Side}Color` is invisible whenever the matching `border{Side}
 * Width` is `0px` — comparing it anyway floods the report with mismatches
 * on a property that paints nothing on either side (an element with no
 * border still has *some* resolved border-color, just never painted). */
const BORDER_COLOR_TO_WIDTH = {
  borderTopColor: 'borderTopWidth',
  borderRightColor: 'borderRightWidth',
  borderBottomColor: 'borderBottomWidth',
  borderLeftColor: 'borderLeftWidth',
};

// #276: outline width/color paint nothing while `outline-style` is `none`
// on both sides (an unset outline still resolves *some* color/width).
const OUTLINE_PAINT_PROPS = new Set(['outlineWidth', 'outlineColor']);

export function isComparable(prop, mikuiValues, shadcnValues) {
  if (
    OUTLINE_PAINT_PROPS.has(prop) &&
    mikuiValues?.outlineStyle === 'none' &&
    shadcnValues?.outlineStyle === 'none'
  ) {
    return false;
  }
  const widthProp = BORDER_COLOR_TO_WIDTH[prop];
  if (!widthProp) return true;
  return !(mikuiValues?.[widthProp] === '0px' && shadcnValues?.[widthProp] === '0px');
}

export function normalizeForCompare(prop, value) {
  return prop === 'boxShadow' ? normalizeBoxShadow(value) : value;
}

/**
 * `reports`: `{ [comboKey]: { mikui: { [targetName]: { [prop]: value } },
 * shadcn: { ... } } }` — `compare-computed-styles.mjs`'s own capture shape.
 * Returns one finding per (combo, target, property) real mismatch.
 */
export function diffReports(reports, targets, properties) {
  const findings = [];
  for (const [combo, { mikui, shadcn }] of Object.entries(reports)) {
    for (const target of targets) {
      const mikuiValues = mikui?.[target.name];
      const shadcnValues = shadcn?.[target.name];
      for (const prop of properties) {
        if (!isComparable(prop, mikuiValues, shadcnValues)) continue;
        const mikuiRaw = mikuiValues?.[prop];
        const shadcnRaw = shadcnValues?.[prop];
        const missing = isMissingValue(mikuiRaw) || isMissingValue(shadcnRaw);
        const mikuiValue = missing ? mikuiRaw : normalizeForCompare(prop, mikuiRaw);
        const shadcnValue = missing ? shadcnRaw : normalizeForCompare(prop, shadcnRaw);
        if (missing || !valuesMatch(mikuiValue, shadcnValue)) {
          findings.push({
            combo,
            target: target.name,
            property: prop,
            mikui: mikuiValue,
            shadcn: shadcnValue,
            mikuiRaw,
            shadcnRaw,
            // An unmeasured applicable value is a finding that no allowlist can excuse.
            ...(missing ? { missing: true } : {}),
          });
        }
      }
    }
  }
  return findings;
}

/**
 * #590: every comparable (combo, target, property) triple as a flat
 * `mikui_conformance::CaseResult`-shaped record — `{ case_id, outcome,
 * detail }`, `outcome` one of `"pass"`/`"fail"` — instead of just
 * `diffReports`'s own mismatch-only `findings`. `case_id` is
 * `${target}/${property}` (no combo suffix): the same gap reproduces
 * across every {theme, width, focus} combination this fixture captures,
 * so `known-gaps.mjs`'s manifest (and `mikui_conformance::KnownGaps`,
 * which tolerates a `case_id` repeating across a `Report`'s cases) key
 * gaps the same way, one entry covering every combo at once.
 */
export function buildCases(reports, targets, properties) {
  const cases = [];
  for (const [combo, { mikui, shadcn }] of Object.entries(reports)) {
    for (const target of targets) {
      const mikuiValues = mikui?.[target.name];
      const shadcnValues = shadcn?.[target.name];
      for (const prop of properties) {
        if (!isComparable(prop, mikuiValues, shadcnValues)) continue;
        const mikuiRaw = mikuiValues?.[prop];
        const shadcnRaw = shadcnValues?.[prop];
        const missing = isMissingValue(mikuiRaw) || isMissingValue(shadcnRaw);
        const mikuiValue = missing ? mikuiRaw : normalizeForCompare(prop, mikuiRaw);
        const shadcnValue = missing ? shadcnRaw : normalizeForCompare(prop, shadcnRaw);
        const caseId = `${target.name}/${prop}`;
        if (!missing && valuesMatch(mikuiValue, shadcnValue)) {
          cases.push({ case_id: caseId, outcome: 'pass', detail: null });
        } else {
          cases.push({
            case_id: caseId,
            outcome: 'fail',
            detail: `@ ${combo}: mikui "${mikuiValue}" vs shadcn "${shadcnValue}"`,
          });
        }
      }
    }
  }
  return cases;
}

/**
 * #411: splits `diffReports`'s findings against `known-gaps.mjs`'s
 * `KNOWN_GAPS` map (keyed `${target}/${property}`, no `@ combo` suffix —
 * see that file's own doc) into `known` (already named, with a reason) and
 * `unknown` (a new regression, or a gap nobody's named yet) — the former
 * must not fail CI, the latter must. `staleKeys` is the complement check
 * `mikui_conformance::KnownGaps` doesn't need to make (every `Report` case
 * is generated fresh from a live comparison; this allowlist is instead a
 * second, hand-maintained source that can drift *stale* — a key whose gap
 * got fixed without the allowlist entry being removed would otherwise keep
 * silently suppressing a finding that no longer exists, defeating the
 * "catch a regression" half of this allowlist's whole purpose) — a
 * `KNOWN_GAPS` key that matched zero actual findings this run.
 */
/**
 * #276: a value scope narrows a known gap to what was measured: the finding
 * is known only if its mikui value is in `mikui` and its shadcn value is in
 * `shadcn` (an array, or `{ light: [...], dark: [...] }` for the finding's
 * theme). `requiresCandidate` scopes also need a stamped candidate
 * (`ctx.candidate`). Keys without a scope accept any value.
 */
export function inValueScope(key, finding, valueScopes, ctx = {}) {
  const scope = valueScopes?.[key];
  if (!scope) return true;
  if (scope.requiresCandidate && ctx.candidate !== true) return false;
  const shadcn = Array.isArray(scope.shadcn) ? scope.shadcn : scope.shadcn?.[finding.theme];
  if (!Array.isArray(shadcn)) return false;
  return scope.mikui.includes(finding.mikui) && shadcn.includes(finding.shadcn);
}

/**
 * Is this a finished, checked, current build of a clean, explicitly listed
 * Input Group production tree? Conditional gaps are derived only from this:
 * the evidence must be `current`, the build stamp must be recorded, and the
 * served-byte check must have completed clean.
 */
export function isStampedCandidate(candidate, candidateTrees) {
  const production = candidate?.source?.production;
  return Boolean(
    candidate?.evidence === 'current' &&
    candidate.build?.sourceDigest && candidate.build?.bundleDigest &&
    servedProblem(candidate.served) === null &&
    production && production.dirty === false && typeof production.tree === 'string' && Object.hasOwn(candidateTrees ?? {}, production.tree),
  );
}

export function partitionFindings(findings, knownGaps, optionalKeys = new Set(), valueScopes = {}, ctx = {}) {
  const known = [];
  const unknown = [];
  const seenKeys = new Set();
  for (const finding of findings) {
    const key = `${finding.target}/${finding.property}`;
    const theme = finding.theme ?? (finding.combo ? parseCombo(finding.combo).theme : undefined);
    if (!finding.missing && Object.hasOwn(knownGaps, key) && inValueScope(key, { ...finding, theme }, valueScopes, ctx)) {
      seenKeys.add(key);
      known.push(finding);
    } else {
      unknown.push(finding);
    }
  }
  // `optionalKeys` (known-gaps.mjs's PLATFORM_DEPENDENT_GAPS) may legitimately
  // not reproduce on another platform's fonts, so they are never stale.
  const staleKeys = Object.keys(knownGaps).filter(
    (key) => !seenKeys.has(key) && !optionalKeys.has(key),
  );
  return { known, unknown, staleKeys };
}

export function formatFindings(findings, notComparable = []) {
  const lines = [];
  if (notComparable.length > 0) {
    lines.push('Not comparable (structural, not a CSS gap):');
    for (const entry of notComparable) {
      lines.push(`  - ${entry.name}: ${entry.reason}`);
    }
    lines.push('');
  }
  if (findings.length === 0) {
    lines.push('Mismatches: none.');
    return lines.join('\n');
  }
  lines.push('Mismatches (component @ theme-width-focus, property: mikui vs shadcn):');
  for (const f of findings) {
    lines.push(`  - ${f.target} @ ${f.combo}, ${f.property}: "${f.mikui}" vs "${f.shadcn}"`);
  }
  return lines.join('\n');
}

/**
 * #276: bounding-box findings. `bounds`: `{ [comboKey]: { mikui: { [target]:
 * {x,y,width,height} }, shadcn: { ... } } }`. `width`/`height` are always
 * compared; `x`/`y` only when both sides captured a non-null offset (the
 * target named a `boundsRoot`). Same tolerance as lengths (`valuesMatch`).
 * Findings use `property: "bounds.<field>"` so they key into
 * `known-gaps.mjs` and `partitionFindings` exactly like style findings.
 */
/**
 * The applicable bounds measurements for one target in one combo. `width` and
 * `height` always apply; `x`/`y` are `null` on both sides when the target has
 * no `boundsRoot` (not applicable, skipped). Anything else that is not a
 * finite number on either side (an absent target, a missing field, one side
 * null) is an applicable measurement that is missing: it never passes.
 */
function boundsMeasurements(a, b, fields, target = {}) {
  const isNum = (v) => typeof v === 'number' && Number.isFinite(v);
  // x/y are applicable exactly when the target names a `boundsRoot`; that is derived from the
  // target definition, never from what a report happens to contain.
  const rooted = Boolean(target?.boundsRoot);
  const out = [];
  for (const field of fields) {
    const av = a?.[field];
    const bv = b?.[field];
    const offset = field === 'x' || field === 'y';
    // A genuinely rootless target has no offsets to compare (null on both panes).
    if (offset && !rooted && isMissingValue(av) && isMissingValue(bv)) continue;
    const missing = !isNum(av) || !isNum(bv);
    out.push({
      field,
      missing,
      mikui: isNum(av) ? `${av}px` : (av ?? null),
      shadcn: isNum(bv) ? `${bv}px` : (bv ?? null),
    });
  }
  return out;
}

export function diffBounds(bounds, targets, fields) {
  const findings = [];
  for (const [combo, { mikui, shadcn }] of Object.entries(bounds)) {
    for (const target of targets) {
      for (const m of boundsMeasurements(mikui?.[target.name], shadcn?.[target.name], fields, target)) {
        if (m.missing || !valuesMatch(m.mikui, m.shadcn)) {
          findings.push({
            combo,
            target: target.name,
            property: `bounds.${m.field}`,
            mikui: m.mikui,
            shadcn: m.shadcn,
            mikuiRaw: m.mikui,
            shadcnRaw: m.shadcn,
            ...(m.missing ? { missing: true } : {}),
          });
        }
      }
    }
  }
  return findings;
}

/** All comparable bounds measurements as `{combo,target,property,status}`
 * rows (pass or gap), same shape as `buildResultRows`'s style rows. */
function boundsRows(bounds, targets, fields) {
  const rows = [];
  for (const [combo, { mikui, shadcn }] of Object.entries(bounds)) {
    for (const target of targets) {
      for (const m of boundsMeasurements(mikui?.[target.name], shadcn?.[target.name], fields, target)) {
        rows.push({
          combo, target, property: `bounds.${m.field}`,
          mikui: m.mikui, shadcn: m.shadcn,
          pass: !m.missing && valuesMatch(m.mikui, m.shadcn),
          ...(m.missing ? { missing: true } : {}),
        });
      }
    }
  }
  return rows;
}

/**
 * #276: a measured scenario is a requested (direction, group width). The
 * default (LTR, the fixture's own width) keeps the legacy combo keys and the
 * legacy `known-gaps.mjs` map; every other scenario has its own id.
 */
export function scenarioOf(direction = 'ltr', groupWidth = null) {
  const gw = groupWidth ? Number(groupWidth) : null;
  const id = direction === 'ltr' && !gw ? 'default' : `${direction}${gw ? `-gw${gw}` : ''}`;
  return { id, direction, groupWidth: gw };
}

/** The scenarios a run measures: directions x widths (default: just LTR at the fixture width). */
export function buildScenarios(directions = [], groupWidths = []) {
  const ds = directions.length ? [...new Set(directions)] : ['ltr'];
  const ws = groupWidths.length ? [...new Set(groupWidths)] : [null];
  return ds.flatMap((d) => ws.map((w) => scenarioOf(d, w)));
}

/** `${theme}-${viewport}-${focus}` for the default scenario, `...@<id>` otherwise. */
export function comboKey(theme, viewport, focus, scenario) {
  return `${theme}-${viewport}-${focus}${scenario.id === 'default' ? '' : `@${scenario.id}`}`;
}

/** Splits a combo key into theme, viewport, focus mode and scenario. */
export function parseCombo(combo) {
  const [base, id = 'default'] = combo.split('@');
  const [theme, viewport, ...focus] = base.split('-');
  const match = /^(ltr|rtl)?(?:-?gw(\d+))?$/.exec(id);
  const scenario = id === 'default' ? scenarioOf() : scenarioOf(match?.[1] ?? 'ltr', match?.[2] ? Number(match[2]) : null);
  return { theme, viewport, focusMode: focus.join('-'), scenario };
}

/**
 * Whether a component's fixture honours the requested scenario flags. Only
 * Input Group has the width cap and `dir` wrapper hooks; any other component
 * with a non-default scenario, or the full matrix with one, is unsupported.
 */
export const SCENARIO_COMPONENTS = ['input-group'];
export function scenarioSupport(component, scenarios) {
  const nondefault = scenarios.filter((sc) => sc.id !== 'default');
  if (nondefault.length === 0) return { ok: true };
  if (component && SCENARIO_COMPONENTS.includes(component)) return { ok: true };
  return {
    ok: false,
    message: `--direction/--group-width (${nondefault.map((sc) => sc.id).join(', ')}) are not supported for ${component ? `component "${component}"` : 'the full matrix'}; supported components: ${SCENARIO_COMPONENTS.join(', ')}`,
  };
}

/** The known-gap map that may classify findings of this scenario: the legacy map only for the default one. */
export function knownGapsFor(scenario, defaultGaps, scenarioGaps = {}) {
  return scenario.id === 'default' ? defaultGaps : scenarioGaps[scenario.id] ?? {};
}

/**
 * Classify findings per scenario so default/LTR gaps never bless RTL or
 * narrow results. Stale entries are only meaningful for the default scenario
 * and only when it ran in every theme (`staleCheck`).
 */
export function partitionByScenario(findings, { scenarios, defaultGaps, scenarioGaps = {}, optionalKeys = new Set(), valueScopes = {}, scopeContext = {}, staleCheck = true }) {
  const known = [];
  const unknown = [];
  let staleKeys = [];
  for (const sc of scenarios) {
    const mine = findings.filter((f) => parseCombo(f.combo).scenario.id === sc.id);
    const gaps = knownGapsFor(sc, defaultGaps, scenarioGaps);
    const part = partitionFindings(mine, gaps, optionalKeys, valueScopes, scopeContext);
    known.push(...part.known);
    unknown.push(...part.unknown);
    if (sc.id === 'default' && staleCheck) staleKeys = part.staleKeys;
    else if (staleCheck && sc.id !== 'default') staleKeys.push(...part.staleKeys.map((k) => `${sc.id}:${k}`));
  }
  return { known, unknown, staleKeys };
}

export function componentOf(target) {
  return target.component ?? target.name.split(/[-\s]/)[0];
}

export function stateOf(target, focusMode) {
  const focused = target.focusMode !== undefined && target.focusMode === focusMode;
  if (focused) return 'focus-visible';
  if (target.state) return target.state === 'focus-visible' ? 'idle' : target.state;
  if (/disabled/.test(target.name)) return 'disabled';
  if (/invalid/.test(target.name)) return 'invalid';
  return 'idle';
}

/**
 * #276: the parity result contract (`mikui-parity-result/1`), the one
 * machine-readable output of `compare-computed-styles.mjs --report`. Each
 * measured row carries reference revision (top level), component, target,
 * state, theme, viewport, direction, backend and the measured property;
 * `status` is `pass` or `gap` (a measured mismatch, `known` when it is
 * allowlisted in known-gaps.mjs). Anything not compared is listed under
 * `unverified`, never omitted. Raw per-combo captures stay out of this
 * file; it is a summary meant for CI artifacts and the Catalogue app.
 */
export function buildResult({ referenceFont = 'lato', run = null, scopeContext = {}, scenarioKnownGaps = {}, scenarios = null, themes = null, valueScopes = {}, reports, bounds, fontReports = {}, targets, properties, boundsFields, knownGaps, unverified, reference, command, candidate = null }) {
  const font = { ...fontBlock(reports, fontReports, targets, referenceFont), referenceFont };
  const rows = [];
  // A target that selects the very same nodes as an always-present one (the
  // focus ring on the first group) would otherwise emit identical idle rows
  // under every focus mode; keep it only for its own focus mode.
  const duplicateIdle = (target, focusMode) => target.focusMode !== undefined && target.focusMode !== focusMode &&
    targets.some((o) => o !== target && o.mikui === target.mikui && o.shadcn === target.shadcn && o.focusMode === undefined);
  const push = (combo, target, property, mikui, shadcn, pass, missing = false) => {
    const { theme, viewport, focusMode, scenario } = parseCombo(combo);
    if (duplicateIdle(target, focusMode)) return;
    const gaps = knownGapsFor(scenario, knownGaps, scenarioKnownGaps);
    const key = `${target.name}/${property}`;
    rows.push({
      component: componentOf(target),
      target: target.name,
      state: stateOf(target, focusMode),
      theme,
      viewport,
      direction: scenario.direction,
      groupWidth: scenario.groupWidth,
      backend: 'dom',
      focusMode,
      scenarioKey: `${componentOf(target)}/${target.name}/${stateOf(target, focusMode)}/${theme}/${viewport}/${focusMode}/${scenario.direction}${scenario.groupWidth ? `/gw${scenario.groupWidth}` : ''}/${property}`,
      property,
      mikui,
      shadcn,
      status: pass ? 'pass' : 'gap',
      // A missing (unmeasured) value is never a known gap, whatever the allowlist says.
      ...(missing ? { missing: true } : {}),
      ...(pass ? {} : { known: !missing && Object.hasOwn(gaps, key) && inValueScope(key, { mikui, shadcn, theme }, valueScopes, scopeContext) }),
    });
  };
  for (const [combo, { mikui, shadcn }] of Object.entries(reports)) {
    for (const target of targets) {
      for (const prop of properties) {
        if (!isComparable(prop, mikui?.[target.name], shadcn?.[target.name])) continue;
        const rawA = mikui?.[target.name]?.[prop];
        const rawB = shadcn?.[target.name]?.[prop];
        const missing = isMissingValue(rawA) || isMissingValue(rawB);
        const a = missing ? rawA ?? null : normalizeForCompare(prop, rawA);
        const b = missing ? rawB ?? null : normalizeForCompare(prop, rawB);
        push(combo, target, prop, a, b, !missing && valuesMatch(a, b), missing);
      }
    }
  }
  for (const r of boundsRows(bounds, targets, boundsFields)) {
    push(r.combo, r.target, r.property, r.mikui, r.shadcn, r.pass, r.missing === true);
  }
  const gaps = rows.filter((r) => r.status === 'gap');
  return {
    schema: 'mikui-parity-result/1',
    reference,
    command,
    // #276: which source and served bundle produced these rows (see
    // `buildCandidate`); consumers must treat `evidence !== 'current'` as
    // unverified.
    candidate,
    font,
    // The styles and bounds are measured in this one scenario only; paired
    // screenshots at other group widths or directions have no measured rows.
    scenario: { direction: 'ltr', groupWidth: 'default', note: 'the legacy default scenario; see `scenarios` for what this run measured' },
    run,
    scenarios: (scenarios ?? [scenarioOf()]).map((sc) => ({ id: sc.id, direction: sc.direction, groupWidth: sc.groupWidth, knownGaps: sc.id === 'default' ? 'known-gaps.mjs' : 'none (default/LTR gaps are never reused)' })),
    themes: themes ?? ['light', 'dark'],
    summary: {
      measured: rows.length,
      pass: rows.length - gaps.length,
      gap: gaps.length,
      knownGap: gaps.filter((r) => r.known).length,
      unverified: unverified.length,
    },
    results: rows,
    unverified: unverified.map((u) => ({ ...u, status: 'unverified' })),
  };
}

/**
 * #276: a `--component` run only compares a subset of targets, so only the
 * known gaps keyed to those targets can match anything. Passing the full map
 * to `partitionFindings` would report every unrelated entry as stale. Scope
 * the map to the selected targets for classification and export; a full run
 * (every target selected) keeps the whole map, so stale-key detection is
 * unchanged there. Keys are `${target}/${property}`.
 */
export function scopeKnownGaps(knownGaps, targets) {
  const names = new Set(targets.map((t) => t.name));
  return Object.fromEntries(
    Object.entries(knownGaps).filter(([key]) => names.has(key.slice(0, key.lastIndexOf('/')))),
  );
}

/** Catalogue slugs the fixture targets under a different name. */
export const COMPONENT_ALIASES = {
  'text-field': 'input',
  'scroll-area': 'scroll',
  'toggle-group': 'toggle',
};

export function supportedComponents(targets) {
  return [...new Set(targets.map(componentOf))].sort();
}

/**
 * #276: classify a `--component` id before any browser work.
 * - `supported`: has fixture targets (alias resolved to the target name).
 * - `unverified`: a known Catalogue page with no fixture yet; the caller
 *   writes a structured unverified result and exits 0.
 * - `unknown`: neither; the caller fails fast and lists what is supported.
 */
export function resolveComponent(id, { targets, planned }) {
  const supported = supportedComponents(targets);
  const resolved = COMPONENT_ALIASES[id] ?? id;
  if (supported.includes(resolved)) return { status: 'supported', component: resolved };
  if (planned.includes(id)) return { status: 'unverified', component: id };
  return { status: 'unknown', component: id, supported, planned };
}

/** #1208: the run modes. `discovery` (default) tolerates a component without a measurement; `release` fails on it. */
export const RUN_MODES = ['discovery', 'release'];

/**
 * #1208: what a requested component with no fixture (no measurement) means
 * for the exit code. Discovery keeps the structured unverified-only report
 * and exit 0; release fails and names the component.
 */
export function unverifiedOutcome(mode, component) {
  if (mode === 'release') {
    return { outcome: 'release-unmeasured', exitCode: 1, message: `release mode: component ${JSON.stringify(component)} has no measurement (no fixture targets); refusing to report it as verified` };
  }
  return { outcome: 'unverified-only', exitCode: 0, message: `${component}: no fixture targets yet; reported as unverified (no browser run).` };
}

/**
 * #1208: the components of `targets` for which no combo captured a non-empty
 * value set on both the product and reference side (sorted, unique).
 */
export function componentsWithoutMeasurements(reports, targets) {
  const filled = (v) => v != null && typeof v === 'object' && Object.keys(v).length > 0;
  const measured = new Set();
  for (const { mikui, shadcn } of Object.values(reports)) {
    for (const t of targets) {
      if (filled(mikui?.[t.name]) && filled(shadcn?.[t.name])) measured.add(componentOf(t));
    }
  }
  return [...new Set(targets.map(componentOf))].filter((c) => !measured.has(c)).sort();
}

/**
 * The structured result for a page without a fixture: same schema as a
 * measured run, no rows, and an `unverified` entry that says why.
 */
export function buildUnverifiedResult({ component, unverified, reference, command }) {
  const entries = [
    {
      component,
      backend: 'dom',
      state: 'all',
      reason: 'No fixture targets for this component yet; nothing was compared against the pinned reference.',
    },
    ...unverified.filter((u) => u.component === component),
  ];
  return {
    schema: 'mikui-parity-result/1',
    reference,
    command,
    summary: { measured: 0, pass: 0, gap: 0, knownGap: 0, unverified: entries.length },
    results: [],
    unverified: entries.map((u) => ({ ...u, status: 'unverified' })),
  };
}

/**
 * Runs `fn` up to `attempts` times, retrying only while `shouldRetry(result)`
 * says the outcome is transient. Returns the last result either way, so a
 * persistent failure is still the caller's to report; nothing is swallowed.
 */
export async function withRetry(fn, shouldRetry, { attempts = 2, onRetry = () => {} } = {}) {
  let result = await fn(1);
  for (let attempt = 2; attempt <= attempts && shouldRetry(result); attempt += 1) {
    onRetry(result, attempt);
    result = await fn(attempt);
  }
  return result;
}

/**
 * #276: the capture jobs for `--out-dir`: one per theme x viewport x state,
 * each producing a pair (reference + Mikui DOM) under the same scripted
 * `?focus=` mode, viewport width and theme the measured styles use.
 */
export function captureJobs(shotTarget, themes, viewports, groupWidths = [null], directions = ['ltr']) {
  const jobs = [];
  for (const { name: viewport, width } of viewports) {
    for (const theme of themes) {
      for (const [state, focus] of Object.entries(shotTarget.focus)) {
        for (const direction of directions) {
          for (const groupWidth of groupWidths) {
            jobs.push({ theme, viewport, width, height: shotTarget.height, state, focus, direction, ...(groupWidth ? { groupWidth } : {}) });
          }
        }
      }
    }
  }
  return jobs;
}

/** Whether `name` is a paired capture of exactly this component (`input` never matches `input-group-*`). */
export function isCaptureImageOf(component, name) {
  return name.startsWith(`${component}-shadcn-`) || name.startsWith(`${component}-mikui-`) ? name.endsWith('.png') : false;
}

export function captureFileName(component, side, job) {
  const gw = job.groupWidth ? `-gw${job.groupWidth}` : '';
  const dir = job.direction && job.direction !== 'ltr' ? `-${job.direction}` : '';
  return `${component}-${side}-${job.theme}-${job.viewport}-${job.state}${gw}${dir}.png`;
}

/**
 * `mikui-parity-captures/1`: the manifest next to the PNGs. `pairs` carry the
 * relative file names for the shadcn reference and the Mikui DOM of the same
 * theme, viewport and state; `compared` is always false (the images are
 * captured for viewing, no pixel diff is made).
 */
export function buildCaptureManifest({ component, jobs, reference, command, candidate = null, digests = {}, observed = {}, referenceFont = null, invocationId = null }) {
  const shadcnFamily = referenceFont?.mode === 'geist' ? 'Geist' : 'Lato';
  const manifest = {
    schema: 'mikui-parity-captures/1',
    invocationId,
    component,
    reference: referenceFont ? { ...reference, font: referenceFont } : reference,
    command,
    candidate,
    compared: false,
    pairs: jobs.map((job) => ({
      theme: job.theme,
      viewport: { name: job.viewport, width: job.width, height: job.height, scale: 1 },
      state: job.state,
      focusMode: job.focus,
      direction: job.direction ?? 'ltr',
      groupWidth: job.groupWidth ?? null,
      observed: {
        shadcn: observed[`shadcn:${captureFileName(component, 'shadcn', job)}`] ?? null,
        mikui: observed[`mikui:${captureFileName(component, 'mikui', job)}`] ?? null,
      },
      backend: 'dom',
      shadcn: captureFileName(component, 'shadcn', job),
      mikui: captureFileName(component, 'mikui', job),
      sha256: {
        shadcn: digests[captureFileName(component, 'shadcn', job)] ?? null,
        mikui: digests[captureFileName(component, 'mikui', job)] ?? null,
      },
      font: {
        shadcn: fontFromObserved(observed[`shadcn:${captureFileName(component, 'shadcn', job)}`], shadcnFamily),
        mikui: fontFromObserved(observed[`mikui:${captureFileName(component, 'mikui', job)}`]),
      },
    })),
  };
  // One summary per pane, only when every capture page agrees; each PNG keeps
  // its own observation above.
  const aggregate = (side) => {
    const all = manifest.pairs.map((p) => p.font[side]);
    if (all.length === 0 || all.some((f) => f === null)) return { normalized: null, mixed: false, source: 'not observed' };
    const values = new Set(all.map((f) => `${f.normalized}/${f.pinFaithful}/${f.resolved}`));
    return { family: all[0].family, resolved: all[0].resolved, normalized: values.size === 1 ? all[0].normalized : null, pinFaithful: values.size === 1 ? all[0].pinFaithful : null, mixed: values.size > 1, source: 'per-capture page observation (document.fonts and computed editor font-family)' };
  };
  manifest.font = { shadcn: aggregate('shadcn'), mikui: aggregate('mikui'), mode: shadcnFamily === 'Geist' ? 'pin-faithful-latin' : 'normalized-lato' };
  return manifest;
}

/**
 * #276: is the bundle that was served the one the current source builds?
 * `stamp` is what build.sh recorded when it built `pkg/`/`dist/`; `source`
 * and `bundle` are measured now (provenance.mjs). `current` only when the
 * stamped source and bundle digests both equal the present ones; `stale`
 * when either moved (so an old build cannot stand in for the new source);
 * `unknown` when identity cannot be established (no stamp or no git).
 */
export function evidenceStatus({ stamp, source, bundle, tooling = null, served = null }) {
  if (bundle?.missing?.length) {
    return { evidence: 'unknown', reason: `incomplete bundle: missing ${bundle.missing.join(', ')}` };
  }
  if (!stamp) return { evidence: 'unknown', reason: 'no build stamp: the bundle was not produced by build.sh' };
  if (!source?.available || !stamp.source?.available) {
    return { evidence: 'unknown', reason: 'git source identity unavailable' };
  }
  if (stamp.bundle?.digest !== bundle.digest) {
    return { evidence: 'stale', reason: 'the served bundle differs from the build stamp (files changed after the build)' };
  }
  if (tooling && (!tooling.complete || stamp.tooling?.digest !== tooling.digest)) {
    return { evidence: tooling.complete ? 'stale' : 'unknown', reason: tooling.complete ? 'the Tailwind install or shadcn source CSS differs from the one that built the bundle' : 'the Tailwind install could not be identified' };
  }
  if (served) {
    if (served.checked !== true) return { evidence: 'unknown', reason: 'the served bytes were not checked (the record must say checked: true)' };
    if (!Array.isArray(served.mismatched) || !Array.isArray(served.notServed) || !served.mismatched.every((x) => typeof x === 'string') || !served.notServed.every((x) => typeof x === 'string')) {
      return { evidence: 'unknown', reason: 'the served-byte record is malformed' };
    }
    if (served.mismatched.length || served.notServed.length) {
      return {
        evidence: served.mismatched.length ? 'stale' : 'unknown',
        reason: served.mismatched.length ? `served bytes differ from the hashed bundle: ${served.mismatched.join(', ')}` : `bundle files never served during the run: ${served.notServed.join(', ')}`,
      };
    }
  }
  if (stamp.source.digest !== source.digest) {
    return { evidence: 'stale', reason: 'the source changed after the bundle was built; rebuild before using this as evidence' };
  }
  return { evidence: 'current', reason: null };
}

/**
 * #276: the one place a recorded served-byte check is judged. Returns null
 * only for a completed (`checked: true`), well-typed (both lists are arrays of
 * strings) and empty record; otherwise `{ code, detail }`.
 */
export function servedProblem(served) {
  if (!served || typeof served !== 'object' || served.checked !== true) {
    return { code: 'served-not-checked', detail: 'the manifest does not record that the served bytes were compared with the hashed bundle' };
  }
  for (const field of ['mismatched', 'notServed']) {
    const list = served[field];
    if (!Array.isArray(list) || !list.every((x) => typeof x === 'string')) {
      return { code: 'served-bytes-unclean', detail: `served.${field} is not an array of strings` };
    }
  }
  if (served.mismatched.length || served.notServed.length) {
    return { code: 'served-bytes-unclean', detail: `mismatched: ${served.mismatched.join(', ') || '-'}; not served: ${served.notServed.join(', ') || '-'}` };
  }
  return null;
}


/** The `candidate` block carried by every result and capture manifest. */
export function buildCandidate({ source, bundle, stamp, tooling = null, served = null }) {
  const status = evidenceStatus({ stamp, source, bundle, tooling, served });
  return {
    evidence: status.evidence,
    reason: status.reason,
    source: source?.available
      ? {
          head: source.head,
          branch: source.branch,
          digest: source.digest,
          production: { tree: source.production.tree, dirty: source.production.dirty, dirtyDigest: source.production.dirtyDigest },
          fixture: { tree: source.fixture.tree, dirty: source.fixture.dirty, dirtyDigest: source.fixture.dirtyDigest, dirtyPaths: source.fixture.dirtyPaths },
          workspace: source.workspace ? { tree: source.workspace.tree, dirty: source.workspace.dirty, dirtyDigest: source.workspace.dirtyDigest, dirtyPaths: source.workspace.dirtyPaths, files: source.workspace.files } : null,
          productionDirtyPaths: source.production.dirtyPaths,
        }
      : { available: false },
    bundle: { digest: bundle.digest, builtAt: bundle.builtAt, files: bundle.files, missing: bundle.missing },
    tooling: tooling ? { digest: tooling.digest, complete: tooling.complete, tailwind: tooling.tailwind, shadcnSourceCssSha256: tooling.shadcnSourceCssSha256, node: tooling.node } : null,
    served: served && served.checked === true ? { checked: true, mismatched: served.mismatched, notServed: served.notServed } : { checked: false },
    build: stamp
      ? { sourceDigest: stamp.source?.digest ?? null, bundleDigest: stamp.bundle?.digest ?? null }
      : null,
  };
}

/**
 * #276: the consumer-side gate for a `mikui-parity-captures/1` manifest.
 * `digestOf(file)` returns the sha256 of the PNG on disk (or null);
 * `current` is the candidate measured now. `ok` only when the manifest says
 * `current`, every PNG matches its recorded digest, and the manifest was
 * produced from the same source and bundle as `current` — so images from an
 * older build, a swapped file, or a manifest with no provenance are never
 * presented as evidence for the present build.
 */
export function verifyCaptureManifest(manifest, { digestOf, current = null }) {
  const problems = validateCaptureManifest(manifest).map((p) => `${p.code}: ${p.detail}`);
  const candidate = manifest.candidate;
  if (!candidate) {
    return { ok: false, evidence: 'unverified', problems: ['manifest has no candidate provenance'] };
  }
  if (candidate.evidence !== 'current') {
    problems.push(`recorded evidence is ${candidate.evidence}: ${candidate.reason ?? 'no reason recorded'}`);
  }
  for (const pair of safePairs(manifest)) {
    for (const side of ['shadcn', 'mikui']) {
      const recorded = pair.sha256?.[side];
      const actual = digestOf(pair[side]);
      if (!recorded) problems.push(`${pair[side]}: no recorded digest`);
      else if (actual === null) problems.push(`${pair[side]}: file missing`);
      else if (actual !== recorded) problems.push(`${pair[side]}: contents changed since capture`);
    }
  }
  const servedIssue = servedProblem(candidate.served);
  if (servedIssue) problems.push(`${servedIssue.code}: ${servedIssue.detail}`);
  if (!isInvocationId(manifest.invocationId)) problems.push('historical-capture: no valid invocation id');
  let evidence = candidate.evidence;
  if (current) {
    const sameBundle = current.bundle?.digest === candidate.bundle?.digest;
    const sameSource = current.source?.digest === candidate.source?.digest;
    if (!sameBundle || !sameSource) {
      problems.push('captured from a different source or bundle than the current build');
      evidence = 'stale';
    }
    if (current.evidence !== 'current') {
      problems.push(`the current build is not verified (${current.evidence})`);
      if (evidence === 'current') evidence = current.evidence;
    }
  }
  if (problems.length > 0 && evidence === 'current') evidence = 'unverified';
  return { ok: problems.length === 0, evidence, problems };
}

/**
 * #276: `mikui-parity-verification/1`, the skinny result of a fresh
 * verification of a capture manifest (`--verify`). `status`:
 *  - `verified`: manifest, every PNG, and the source/bundle identity measured
 *    now all agree and the build is stamped current;
 *  - `stale`: the manifest was captured from a different source or served
 *    bundle than the current one;
 *  - `failed`: a PNG is missing or changed since capture;
 *  - `unverified`: provenance or the expected identity is missing/unknown
 *    (no manifest provenance, no build stamp, no git), or the manifest is
 *    unreadable. Never `verified` by default.
 * The result is a snapshot: `checked` records exactly what was compared, and
 * `stillCurrent` is the only way to reuse a stored one.
 */
export function buildVerificationResult({ manifest, manifestSha256 = null, digestOf, pngInfoOf = () => null, current, verifiedAt, command = null, unlisted = [] }) {
  const problems = [];
  const files = [];
  let status;
  if (!manifest) {
    status = 'unverified';
    problems.push({ code: 'manifest-unreadable', detail: 'the capture manifest could not be read' });
  } else {
    const base = verifyCaptureManifest(manifest, { digestOf, current });
    const structural = validateCaptureManifest(manifest);
    for (const p of structural) problems.push(p);
    for (const file of unlisted) problems.push({ code: 'unlisted-file', detail: file });
    const candidate = manifest.candidate;
    let tampered = false;
    for (const pair of safePairs(manifest)) {
      for (const side of ['shadcn', 'mikui']) {
        const recorded = pair.sha256?.[side] ?? null;
        const actual = digestOf(pair[side]);
        let state = 'ok';
        if (!recorded) state = 'no-recorded-digest';
        else if (actual === null) state = 'missing';
        else if (actual !== recorded) state = 'changed';
        let width = null;
        let height = null;
        if (state === 'ok') {
          const info = pngInfoOf(pair[side]);
          width = info?.width ?? null;
          height = info?.height ?? null;
          if (!info?.ok) {
            state = 'invalid-png';
            problems.push({ code: 'png-invalid', detail: `${pair[side]}: ${info?.reason ?? 'not decoded'}` });
          } else if (width !== pair.viewport?.width || height !== pair.viewport?.height) {
            state = 'wrong-dimensions';
            problems.push({ code: 'png-dimensions', detail: `${pair[side]}: ${width}x${height}, expected ${pair.viewport?.width}x${pair.viewport?.height}` });
          }
        }
        if (['missing', 'changed', 'invalid-png', 'wrong-dimensions'].includes(state)) tampered = true;
        files.push({ file: pair[side], state, sha256: actual, width, height });
        if (['missing', 'changed', 'no-recorded-digest'].includes(state)) problems.push({ code: `png-${state}`, detail: pair[side] });
      }
    }
    const expectedMissing = !current || current.evidence === 'unknown' || !current.source?.digest || !current.bundle?.digest;
    if (!candidate) problems.push({ code: 'no-provenance', detail: 'manifest has no candidate block' });
    if (expectedMissing) problems.push({ code: 'expected-identity-missing', detail: current?.reason ?? 'no expected source/bundle identity' });
    const moved = candidate && !expectedMissing && (candidate.source?.digest !== current.source?.digest || candidate.bundle?.digest !== current.bundle?.digest);
    if (moved) problems.push({ code: 'candidate-moved', detail: 'captured from a different source or served bundle than the current one' });
    const servedIssue = candidate ? servedProblem(candidate.served) : null;
    if (servedIssue) problems.push(servedIssue);
    const historical = !isInvocationId(manifest?.invocationId);
    if (historical) problems.push({ code: 'historical-capture', detail: 'the capture manifest has no valid invocation id: an older archive, historical and not current' });
    if (candidate && candidate.evidence !== 'current') problems.push({ code: 'recorded-evidence-not-current', detail: `${candidate.evidence}: ${candidate.reason ?? ''}` });
    if (tampered) status = 'failed';
    else if (structural.length > 0 || unlisted.length > 0) status = 'unverified';
    else if (moved || historical) status = 'stale';
    else if (base.ok && !expectedMissing && problems.length === 0) status = 'verified';
    else status = 'unverified';
  }
  return {
    schema: 'mikui-parity-verification/1',
    status,
    verifiedAt,
    command,
    component: manifest?.component ?? null,
    problems,
    files,
    checked: {
      manifestSha256,
      captureInvocationId: manifest?.invocationId ?? null,
      recordedSourceDigest: manifest?.candidate?.source?.digest ?? null,
      recordedBundleDigest: manifest?.candidate?.bundle?.digest ?? null,
      expectedSourceDigest: current?.source?.digest ?? null,
      expectedBundleDigest: current?.bundle?.digest ?? null,
      expectedEvidence: current?.evidence ?? null,
    },
  };
}

/**
 * Can a stored verification still be shown as currently verified? Only when
 * it said `verified` and a fresh run on the same manifest, PNG bytes, source
 * and bundle identity would produce the identical `checked` block and file
 * digests. Anything else (including a missing fresh result) is `false`: the
 * stored result is then only "last verified" history.
 */
export function stillCurrent(stored, fresh) {
  if (!stored || !fresh || stored.status !== 'verified' || fresh.status !== 'verified') return false;
  const same = JSON.stringify(stored.checked) === JSON.stringify(fresh.checked);
  const sameFiles = JSON.stringify(stored.files) === JSON.stringify(fresh.files);
  return same && sameFiles;
}

/**
 * #276: the `font` block for results and capture manifests, from the
 * computed `font-family` each pane actually reported (`reports[key][side]`
 * maps target -> property -> value). `normalized` is true when the pane
 * resolves the fixture's Lato override instead of the pinned default stack,
 * so a consumer can show "pinned default" only when both panes report
 * `normalized: false`. Unmeasured sides stay null (never assumed).
 */
export const FACE_STATUSES = ['unloaded', 'loading', 'loaded', 'error'];

/** The first (resolved) family of a CSS font-family list, quotes stripped: `"Geist", system-ui` -> `Geist`. */
export function resolvedFamily(list) {
  if (typeof list !== 'string') return '';
  return list.split(',')[0].trim().replace(/^["']|["']$/g, '');
}

/** Face load state for exactly `family` (not a substring match); `invalid` when malformed. */
function faceState(info, family = 'Lato') {
  if (!info || typeof info !== 'object' || !Array.isArray(info.faces)) return { invalid: true };
  const ok = info.faces.every((x) => x && typeof x === 'object' && typeof x.family === 'string' && FACE_STATUSES.includes(x.status));
  if (!ok) return { invalid: true };
  const own = info.faces.filter((x) => x.family === family);
  return { faces: own, loaded: own.some((x) => x.status === 'loaded') && !own.some((x) => x.status === 'error' || x.status === 'loading') };
}

export function fontBlock(reports, fontReports = {}, targets = null, referenceFont = 'lato') {
  const names = targets ? new Set(targets.map((t) => t.name)) : null;
  // The computed families of the selected targets in every measured combo and
  // scenario (not just the first one found on the page).
  const families = (side) => {
    const found = new Set();
    for (const perSide of Object.values(reports)) {
      for (const [name, props] of Object.entries(perSide?.[side] ?? {})) {
        if (names && !names.has(name)) continue;
        if (typeof props?.fontFamily === 'string') found.add(props.fontFamily);
      }
    }
    return [...found];
  };
  // Every selected target is required: the producer captures all of them on both panes in every
  // combination, so a target absent from a pane (even from both panes in every combination) is
  // reported, never inferred away from the keys observed. Only a legacy call with no selection
  // falls back to the observed keys.
  const required = targets
    ? targets.map((t) => t.name)
    : [...new Set(Object.values(reports).flatMap((perSide) => ['mikui', 'shadcn'].flatMap((s) => Object.keys(perSide?.[s] ?? {}))))];
  const incompleteFamilies = (side) => {
    const missing = [];
    for (const [combo, perSide] of Object.entries(reports)) {
      const here = perSide?.[side] ?? {};
      const lacks = (n) => typeof here[n]?.fontFamily !== 'string';
      if (!required.length || required.every(lacks)) missing.push(`${combo}: no selected target font-family`);
      else for (const n of required) if (lacks(n)) missing.push(`${combo}: ${n}`);
    }
    return missing;
  };
  const one = (side) => {
    const fams = families(side);
    const incomplete = incompleteFamilies(side);
    const combos = Object.keys(reports);
    const missing = combos.filter((c) => !fontReports[c]?.[side]);
    const infos = combos.map((c) => fontReports[c]?.[side]).filter(Boolean);
    const pinned = side === 'shadcn' && referenceFont === 'geist';
    const want = pinned ? 'Geist' : 'Lato';
    const states = infos.map((x) => faceState(x, want));
    const invalid = states.some((x) => x.invalid);
    const valid = states.filter((x) => !x.invalid);
    const loaded = !infos.length || invalid || missing.length ? null : valid.every((x) => x.loaded);
    const declaresLato = fams.length && !incomplete.length ? fams.every((f) => resolvedFamily(f) === want) : fams.length ? false : null;
    return {
      family: fams[0] ?? null,
      families: fams,
      mixed: fams.length > 1,
      incompleteFamilies: incomplete,
      override: infos.length ? { variable: '--font-sans', value: infos[0].override ?? null, declared: declaresLato } : null,
      loadStatus: infos.length || missing.length ? { loaded, faces: valid[0]?.faces ?? null, invalid, observations: infos.length, missingObservations: missing } : null,
      // `normalized` means the same-font Lato diagnostic only; the pin-faithful
      // reference face is a different font than the product's and never normalizes.
      mode: pinned ? 'pin-faithful-latin' : 'normalized-lato',
      expectedFamily: want,
      pinFaithful: pinned ? (declaresLato === null ? null : declaresLato && loaded === true) : null,
      normalized: pinned ? false : declaresLato === null ? null : declaresLato && loaded === true,
      source: fams.length ? 'computed font-family of the selected targets across every measured combo and document.fonts load status of each pane' : 'not measured',
    };
  };
  return { shadcn: one('shadcn'), mikui: one('mikui') };
}

const FILE_NAME = /^[A-Za-z0-9._-]+\.png$/;

/**
 * #276: structural validation of a `mikui-parity-captures/1` manifest. A
 * manifest that is not this schema, has no pairs, or names paths instead of
 * plain file names is invalid and can never verify (an empty capture set must
 * not read as "verified").
 */
const INVOCATION_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
export const isInvocationId = (value) => typeof value === 'string' && INVOCATION_ID.test(value);

/** The keys `buildCaptureManifest` writes; anything else is an assertion the schema does not define. */
const CAPTURE_MANIFEST_KEYS = new Set(['schema', 'invocationId', 'component', 'reference', 'command', 'candidate', 'compared', 'pairs', 'font']);
const CAPTURE_PAIR_KEYS = new Set(['theme', 'viewport', 'state', 'focusMode', 'direction', 'groupWidth', 'observed', 'backend', 'shadcn', 'mikui', 'sha256', 'font']);

export function validateCaptureManifest(manifest) {
  const problems = [];
  const bad = (code, detail) => problems.push({ code, detail });
  if (!manifest || typeof manifest !== 'object') return [{ code: 'invalid-manifest', detail: 'not an object' }];
  if (manifest.schema !== 'mikui-parity-captures/1') bad('invalid-manifest', `schema is ${JSON.stringify(manifest.schema)}`);
  if (typeof manifest.component !== 'string' || !manifest.component) bad('invalid-manifest', 'no component');
  if (manifest.candidate !== undefined && manifest.candidate !== null && (typeof manifest.candidate !== 'object' || Array.isArray(manifest.candidate))) bad('invalid-manifest', 'candidate is not an object');
  const declaredMode = manifest.reference?.font?.mode ?? 'lato';
  if (!['lato', 'geist'].includes(declaredMode)) bad('invalid-manifest', `reference.font.mode ${JSON.stringify(declaredMode)} is not lato or geist`);
  const geist = declaredMode === 'geist';
  // The declared reference face must agree with the labelled summary and the observations below.
  if (manifest.font?.mode !== undefined && manifest.font.mode !== (geist ? 'pin-faithful-latin' : 'normalized-lato')) bad('font-mode-mismatch', `manifest.font.mode ${JSON.stringify(manifest.font.mode)} does not match the declared reference font ${declaredMode}`);
  // A current, verifiable capture set carries the invocation that produced it; older archives without one are historical.
  if (manifest.invocationId !== undefined && manifest.invocationId !== null && !isInvocationId(manifest.invocationId)) bad('invalid-manifest', 'invocationId is not a valid invocation id');
  if (!Array.isArray(manifest.pairs)) bad('invalid-manifest', 'pairs is missing or not an array');
  else if (manifest.pairs.length === 0) bad('empty-capture-set', 'pairs is empty');
  else {
    const seen = new Set();
    manifest.pairs.forEach((pair, i) => {
      const at = `pairs[${i}]`;
      if (!pair || typeof pair !== 'object') return bad('invalid-manifest', `${at} is not an object`);
      for (const key of Object.keys(pair)) {
        if (!CAPTURE_PAIR_KEYS.has(key)) bad('unsupported-assertion', `${at}.${key} is not part of mikui-parity-captures/1`);
      }
      if (pair.backend !== 'dom') bad('unsupported-assertion', `${at}.backend is ${JSON.stringify(pair.backend)}, the capture schema only supports "dom"`);
      for (const side of ['shadcn', 'mikui']) {
        if (typeof pair[side] !== 'string' || !FILE_NAME.test(pair[side])) bad('invalid-manifest', `${at}.${side} is not a plain .png file name`);
        else if (seen.has(pair[side])) bad('invalid-manifest', `${at}.${side} repeats ${pair[side]}`);
        else seen.add(pair[side]);
        if (!/^[0-9a-f]{64}$/.test(pair.sha256?.[side] ?? '')) bad('invalid-manifest', `${at}.sha256.${side} is not a sha256`);
      }
      if (!['light', 'dark'].includes(pair.theme)) bad('invalid-manifest', `${at}.theme`);
      if (!(pair.viewport?.width > 0 && pair.viewport?.height > 0)) bad('invalid-manifest', `${at}.viewport`);
      if (!['ltr', 'rtl'].includes(pair.direction)) bad('invalid-manifest', `${at}.direction`);
      if (!['idle', 'focus-visible'].includes(pair.state)) bad('invalid-manifest', `${at}.state`);
      if (!pair.observed?.shadcn || !pair.observed?.mikui) bad('no-observation', `${at} has no same-page observation for both panes`);
      else {
        for (const side of ['shadcn', 'mikui']) {
          // Geist mode: the reference must resolve to a loaded Geist face and the product to a loaded Lato face
          // (Lato on both sides is the same-font diagnostic, not a pin-faithful capture).
          const expectFamily = geist && side === 'shadcn' ? 'Geist' : 'Lato';
          for (const problem of checkShotReport(pair.observed[side], pair, { expectFamily })) bad(/font|Geist|Lato/.test(problem) ? 'font-mode-mismatch' : 'capture-check-failed', `${at}.${side}: ${problem}`);
        }
      }
    });
  }
  // A capture manifest is images for viewing: it asserts nothing was compared, and nothing else the
  // schema does not define. `compared: true` (or any unsupported claim such as a verdict) is rejected.
  if (manifest.compared !== false) bad('unsupported-assertion', `compared is ${JSON.stringify(manifest.compared)}, the capture schema only supports false`);
  for (const key of Object.keys(manifest)) {
    if (!CAPTURE_MANIFEST_KEYS.has(key)) bad('unsupported-assertion', `manifest.${key} is not part of mikui-parity-captures/1`);
  }
  return problems;
}

/**
 * #276: what the page itself measured in the same instance that produced the
 * PNG (`isolateForShot`'s `shot-report`), checked against the requested pair:
 * the page was ready, the viewport and group width are what was asked, the
 * group and its editor resolved the requested direction, the start addon sits
 * on the start side, and focus is where the state says. Returns problems.
 */
export function checkShotReport(report, pair, { expectFamily = null } = {}) {
  try {
    return checkShotReportUnsafe(report, pair, expectFamily);
  } catch (error) {
    return [`malformed observation: ${error.message}`];
  }
}

/** #1214: the shot report of a matrix family (`familyShotReport`) against the requested capture. */
function checkFamilyShotReport(report, pair, expectFamily) {
  const problems = [];
  const want = pair.direction ?? 'ltr';
  if (report.ready !== true) problems.push('page self-check did not pass');
  if (report.theme !== pair.theme) problems.push(`theme ${report.theme} != ${pair.theme}`);
  if (report.state !== pair.state) problems.push(`state ${report.state} != ${pair.state}`);
  if (report.direction !== want) problems.push(`direction ${report.direction} != ${want}`);
  if (report.viewport?.width !== pair.viewport?.width) problems.push(`viewport width ${report.viewport?.width} != ${pair.viewport?.width}`);
  if (report.viewport?.height !== pair.viewport?.height) problems.push(`viewport height ${report.viewport?.height} != ${pair.viewport?.height}`);
  if (report.viewport?.dpr !== 1) problems.push(`device pixel ratio ${report.viewport?.dpr} != 1`);
  if (!(report.box?.width > 0 && report.box?.height > 0)) problems.push('the measured box has no size');
  if (!(report.text?.bounds?.width > 0 && report.text?.bounds?.height > 0)) problems.push('the measured text line has no size');
  const font = fontFromObserved(report, expectFamily ?? 'Lato');
  if (!font?.matches) problems.push(`the measured text does not resolve to a loaded ${expectFamily ?? 'Lato'} face (${font?.resolved ?? 'none'})`);
  return problems;
}

function checkShotReportUnsafe(report, pair, expectFamily = null) {
  const problems = [];
  if (!report || typeof report !== 'object') return ['no shot report'];
  if (report.component !== undefined) return checkFamilyShotReport(report, pair, expectFamily);
  if (report.ready !== true) problems.push('page self-check did not pass');
  const want = pair.direction ?? 'ltr';
  if (report.direction?.group !== want) problems.push(`group direction ${report.direction?.group} != ${want}`);
  if (report.direction?.editor !== want) problems.push(`editor direction ${report.direction?.editor} != ${want}`);
  if (report.viewport?.width !== pair.viewport?.width) problems.push(`viewport width ${report.viewport?.width} != ${pair.viewport?.width}`);
  if (pair.groupWidth && !(Math.abs((report.group?.width ?? -1) - pair.groupWidth) <= 0.5)) {
    problems.push(`group width ${report.group?.width} != ${pair.groupWidth}`);
  }
  if (!(report.group?.width > 0 && report.group?.height > 0)) problems.push('group has no size');
  if (report.placement?.startBeforeEnd === undefined) problems.push('no start/end placement observed');
  else if (report.placement.startBeforeEnd !== (want === 'ltr')) problems.push(`start addon is not on the ${want === 'ltr' ? 'left' : 'right'}`);
  if (report.viewport?.height !== pair.viewport?.height) problems.push(`viewport height ${report.viewport?.height} != ${pair.viewport?.height}`);
  if (report.viewport?.dpr !== 1) problems.push(`device pixel ratio ${report.viewport?.dpr} != 1`);
  if (pair.state === 'focus-visible') {
    if (report.focus?.editorFocused !== true) problems.push(`the group editor is not the focus-visible element (active: ${report.focus?.active ?? 'none'})`);
  } else if (report.focus?.withinGroup !== false || report.focus?.editorFocused === true) {
    problems.push('focus is inside the group but the state is idle');
  }
  const font = fontFromObserved(report, expectFamily ?? 'Lato');
  if (!font) problems.push('no computed editor font-family and well-formed font faces from this page');
  else if (expectFamily) {
    // The pin-faithful reference must really be that face, resolved first and loaded; never a fallback.
    if (!font.declaresLato) problems.push(`expected the computed editor font-family to resolve to ${expectFamily}, got ${font.resolved}`);
    else if (!font.matches) problems.push(`${expectFamily} is declared but no ${expectFamily} face loaded or one failed`);
  } else if (font.declaresLato && !font.matches) problems.push('Lato is declared but no Lato face loaded or one failed');
  return problems;
}

/**
 * #276: compare what the servers actually sent (`served`: path -> sha256 of
 * the response body) with the hashed bundle (`bundleFiles`: path -> sha256).
 * `mismatched`: served bytes differ from the hash taken at start;
 * `notServed`: a bundle file no page ever requested (the run did not load the
 * panes it claims to have captured).
 */
export function checkServed(bundleFiles, served) {
  const mismatched = [];
  const notServed = [];
  for (const [name, digest] of Object.entries(bundleFiles)) {
    const seen = served[name] ?? served[`/${name}`];
    if (!seen || seen.size === 0) notServed.push(name);
    else if ([...seen].some((d) => d !== digest)) mismatched.push(name);
  }
  return { mismatched, notServed };
}

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();
const crc32 = (bytes) => {
  let c = 0xffffffff;
  for (const b of bytes) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};

/**
 * #276: actually decode a PNG payload (signature, every chunk CRC, IHDR,
 * inflated scanline data length) and return its real dimensions. A zero-byte
 * file, plain text or a truncated/corrupt image is `{ ok: false }` with why.
 */
const PNG_SUPPORTED = { 2: { channels: 3 }, 6: { channels: 4 } };

export function decodePng(bytes) {
  const fail = (reason) => ({ ok: false, width: null, height: null, reason });
  if (!bytes || bytes.length < 8 + 25 + 12) return fail('too short to be a PNG');
  const buf = Buffer.from(bytes);
  if (!buf.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))) return fail('not a PNG (bad signature)');
  let offset = 8;
  let header = null;
  const idat = [];
  let hasPalette = false;
  let ended = false;
  while (offset + 12 <= buf.length) {
    const length = buf.readUInt32BE(offset);
    const type = buf.toString('latin1', offset + 4, offset + 8);
    const end = offset + 8 + length;
    if (end + 4 > buf.length) return fail(`chunk ${type} is truncated`);
    const data = buf.subarray(offset + 8, end);
    if (crc32(buf.subarray(offset + 4, end)) !== buf.readUInt32BE(end)) return fail(`chunk ${type} fails its CRC`);
    if (type === 'IHDR') {
      if (length !== 13) return fail('bad IHDR length');
      header = { width: data.readUInt32BE(0), height: data.readUInt32BE(4), depth: data[8], color: data[9], compression: data[10], filterMethod: data[11], interlace: data[12] };
    } else if (type === 'PLTE') {
      // Only a suggested palette may appear in RGB/RGBA: before the image data, once, whole RGB triples.
      if (idat.length > 0) return fail('PLTE after IDAT');
      if (hasPalette) return fail('more than one PLTE chunk');
      if (length === 0 || length % 3 !== 0 || length > 768) return fail(`malformed PLTE (${length} bytes)`);
      hasPalette = true;
    } else if (type === 'IDAT') idat.push(data);
    else if (type === 'IEND') {
      ended = true;
      break;
    }
    offset = end + 4;
  }
  if (!header) return fail('no IHDR');
  if (!ended) return fail('no IEND');
  if (!(header.width > 0 && header.height > 0)) return fail('zero dimension');
  // Producer contract: every capture this tooling writes or verifies is a non-interlaced 8-bit RGB
  // (browser CDP screenshots) or RGBA (native screenshot binary) PNG; all 232 archived captures are.
  // Anything else (indexed, grayscale, 16-bit, interlaced) is unsupported, not decoded or guessed at.
  const channels = PNG_SUPPORTED[header.color]?.channels;
  if (!channels || header.depth !== 8) return fail(`unsupported PNG encoding (color type ${header.color}, ${header.depth}-bit); captures must be 8-bit RGB or RGBA`);
  if (header.compression !== 0 || header.filterMethod !== 0) return fail(`unsupported PNG compression/filter method (${header.compression}/${header.filterMethod})`);
  if (header.interlace !== 0) return fail(`unsupported PNG interlace method ${header.interlace}; captures are non-interlaced`);
  let raw;
  try {
    raw = inflateSync(Buffer.concat(idat));
  } catch (error) {
    return fail(`image data does not inflate: ${error.message}`);
  }
  if (idat.length === 0) return fail('no IDAT');
  const stride = header.width * channels;
  if (raw.length !== header.height * (1 + stride)) return fail('image data length does not match the dimensions');
  for (let row = 0; row < header.height; row++) {
    if (raw[row * (1 + stride)] > 4) return fail(`scanline ${row} has illegal filter type ${raw[row * (1 + stride)]}`);
  }
  return { ok: true, width: header.width, height: header.height, reason: null };
}

/** Pairs, or an empty list when the manifest's shape cannot be traversed. */
export const safePairs = (manifest) => (Array.isArray(manifest?.pairs) ? manifest.pairs.filter((p) => p && typeof p === 'object') : []);

/** A per-PNG font summary from that capture page's own observation. */
export function fontFromObserved(report, want = 'Lato') {
  const f = report?.fonts;
  const family = typeof report?.editorFamily === 'string' ? report.editorFamily.trim() : '';
  if (!family || !f || typeof f !== 'object' || !Array.isArray(f.faces)) return null;
  const state = faceState(f, want);
  if (state.invalid) return null;
  // The exact resolved (first) family of the measured editor must be `want`, and a face with
  // exactly that family must have loaded; on-demand faces the page never needs may stay `unloaded`.
  const declares = resolvedFamily(family) === want;
  const matches = declares && state.faces.length > 0 && state.loaded === true;
  return {
    family,
    resolved: resolvedFamily(family),
    expected: want,
    declaresLato: declares,
    loaded: state.faces.length ? state.loaded : null,
    matches,
    // `normalized` is the same-font Lato diagnostic only; `pinFaithful` is the Geist reference face.
    normalized: want === 'Lato' ? matches : false,
    pinFaithful: want === 'Geist' ? matches : null,
    override: typeof f.override === 'string' ? f.override : null,
  };
}

/**
 * #276: which candidate-dependent known-gap keys may be absent for this run.
 * Required (an empty set) when the candidate's clean production tree is a
 * listed Input Group candidate; tolerated for the base and for anything not
 * explicitly identified (dirty or unknown trees).
 */
export function candidateOptionalKeys(candidate, dependentKeys, candidateTrees) {
  return isStampedCandidate(candidate, candidateTrees) ? new Set() : new Set(dependentKeys);
}

/**
 * #276: the command actually run, rebuilt from the parsed options so a result
 * never claims it came from a different scenario than it measured.
 */
export function commandLine({ component = null, reportPath = null, outDir = null, themeArg = 'both', directions = [], groupWidths = [], referenceFont = 'lato' }) {
  const parts = ['node examples/shadcn-parity/compare-computed-styles.mjs'];
  if (component) parts.push(`--component ${component}`);
  if (themeArg && themeArg !== 'both') parts.push(`--theme ${themeArg}`);
  if (referenceFont && referenceFont !== 'lato') parts.push(`--reference-font ${referenceFont}`);
  for (const d of [...new Set(directions)]) parts.push(`--direction ${d}`);
  for (const w of [...new Set(groupWidths)]) parts.push(`--group-width ${w}`);
  if (outDir) parts.push(`--out-dir ${outDir}`);
  if (reportPath) parts.push(`--report ${reportPath}`);
  return parts.join(' ');
}

/**
 * #276: the DOM RTL coverage entry is unverified only until an RTL scenario
 * was really measured (a completed run, in every theme); anything not
 * measured stays listed.
 */
export function deriveUnverified(unverified, { scenarios, measuredThemes, allThemes }) {
  const rtlMeasured = scenarios.some((sc) => sc.direction === 'rtl');
  const complete = allThemes.every((t) => measuredThemes.includes(t));
  return unverified.flatMap((u) => {
    if (!(u.backend === 'dom' && u.state === 'rtl' && SCENARIO_COMPONENTS.includes(u.component) && rtlMeasured)) return [u];
    if (complete) return [];
    return [{ ...u, reason: `RTL was measured only in the ${measuredThemes.join(', ')} theme(s) of this run.` }];
  });
}

/**
 * #276: one report lifecycle for run and verify. An invocation moves any older
 * file at its report path aside and writes an `incomplete` marker (with a fresh
 * `invocationId`) before doing anything else; the final result carries the
 * same id and is written only after every requested product finished. Any
 * exit before that (a thrown error, a bad argument, `process.exit`) is turned
 * into an explicit `failed` marker with the same id by the CLI's exit hook.
 */
export function incompleteResult({ component = null, command, reference = {}, reason = 'the invocation did not complete', invocationId = null, outcome = 'incomplete', exitCode = null }) {
  return {
    schema: 'mikui-parity-result/1',
    reference,
    command,
    candidate: null,
    font: null,
    run: { invocationId, outcome, exitCode, newMismatches: null, staleKeys: null, reason, component },
    scenarios: [],
    themes: [],
    summary: { measured: 0, pass: 0, gap: 0, knownGap: 0, unverified: 0 },
    results: [],
    unverified: [],
  };
}

/** The verification-report twin of `incompleteResult`: never `verified`. */
export function incompleteVerification({ command, invocationId = null, outcome = 'incomplete', exitCode = null, reason = 'the invocation did not complete' }) {
  return {
    schema: 'mikui-parity-verification/1',
    status: 'unverified',
    verifiedAt: null,
    command,
    component: null,
    problems: [{ code: 'invocation-incomplete', detail: reason }],
    files: [],
    checked: {},
    run: { invocationId, outcome, exitCode, reason },
  };
}

/**
 * #276: move an earlier output aside instead of leaving it at the live path
 * (or deleting it): `<dir>/<name>` becomes `<dir>/<name>.superseded-<mtime>`
 * (or lands in `into`). Historical run directories under other ids are never
 * touched. Returns the new path, or null when nothing was there.
 */
export function supersede(path, into = null) {
  if (!existsSync(path)) return null;
  const stamp = statSync(path).mtime.toISOString().replace(/[:.]/g, '-');
  const base = basename(path);
  const dir = into ?? dirname(path);
  mkdirSync(dir, { recursive: true });
  let target = join(dir, into ? `${stamp}-${base}` : `${base}.superseded-${stamp}`);
  for (let n = 1; existsSync(target); n++) target = `${target}.${n}`;
  renameSync(path, target);
  return target;
}

/**
 * #1214: the capture matrix's validation, run before any metric. `expected` is
 * one entry per image (source, family, state, theme and the request);
 * `captures` holds what each source observed, keyed like `expected` by
 * `matrixKey`. Every problem is a named failure with its source and field: a
 * capture that fails here is never compared, so it cannot be reported as a
 * visual difference.
 */
export const matrixKey = (e) => `${e.family}/${e.state}/${e.theme}/${e.source}`;

/** The face file (`files`: weight -> file) that CSS font matching selects for `weight`, or `null`. */
export function faceFileFor(weight, files) {
  const want = Number(weight);
  if (!(want > 0)) return null;
  const weights = Object.keys(files).map(Number).sort((a, b) => a - b);
  const lighter = weights.filter((w) => w < want).reverse();
  const heavier = weights.filter((w) => w >= want);
  // Up to 500, lighter faces come before heavier ones, except that 400 to 500 first looks up to 500.
  const first = heavier.filter((w) => w === want || (want >= 400 && w <= 500));
  const order = want > 500 ? [...heavier, ...lighter] : [...first, ...lighter, ...heavier];
  return files[order[0]] ?? null;
}

export function validateMatrixCaptures(expected, captures) {
  const failures = [];
  for (const want of expected) {
    const got = captures[matrixKey(want)];
    const fail = (field, expectedValue, actual) => failures.push({
      source: want.source, family: want.family, state: want.state, theme: want.theme, field, expected: expectedValue, actual: actual ?? null,
    });
    const check = (field, expectedValue, actual) => { if (actual !== expectedValue) fail(field, expectedValue, actual); };
    if (!got?.image?.ok) {
      fail('image', 'a readable PNG', got?.image?.reason ?? 'missing');
      continue;
    }
    const seen = got.observed ?? {};
    check('theme', want.theme, seen.theme);
    check('state', want.state, seen.state);
    check('direction', want.direction, seen.direction);
    check('viewport', `${want.width}x${want.height}`, `${seen.viewport?.width}x${seen.viewport?.height}`);
    check('scale', want.scale, seen.scale);
    // The pixels must be the logical size times the scale, whatever was reported.
    check('image.size', `${want.width * want.scale}x${want.height * want.scale}`, `${got.image.width}x${got.image.height}`);
    check('font.resolved', want.font.family, seen.font?.resolved);
    check('font.loaded', true, seen.font?.loaded);
    const digests = Object.entries(seen.font?.digests ?? {});
    if (digests.length === 0) fail('font.digest', 'a digest of every loaded face', 'none');
    for (const [file, digest] of digests) if (want.font.digests[file] !== digest) fail('font.digest', `${file} ${want.font.digests[file] ?? '(not a requested face)'}`, `${file} ${digest}`);
    // The face that paints the measured text must be among the loaded ones: another
    // Lato face being loaded proves nothing about it. The Graphics renderer checks
    // the face of every glyph run itself (`fontResolved`) and reports no weight.
    if (want.source !== 'graphics') {
      const face = faceFileFor(seen.text?.fontWeight, want.font.files);
      if (!face) fail('font.face', 'the weight of the measured text', seen.text?.fontWeight);
      else if (digests.length > 0 && !(face in seen.font.digests)) fail('font.face', `${face} (weight ${seen.text.fontWeight}) loaded`, digests.map(([file]) => file).join(', '));
    }
    check('text.string', want.string, seen.text?.string);
    check('text.lineCount', 1, seen.text?.lineCount);
    if (!(seen.box?.width > 0 && seen.box?.height > 0)) fail('box', 'a measured box', 'none');
    if (!(seen.text?.bounds?.width > 0 && seen.text?.bounds?.height > 0)) fail('text.bounds', 'a measured text line', 'none');
  }
  return failures;
}
