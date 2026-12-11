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
export function valuesMatch(a, b) {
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

export function isComparable(prop, mikuiValues, shadcnValues) {
  const widthProp = BORDER_COLOR_TO_WIDTH[prop];
  if (!widthProp) return true;
  return !(mikuiValues[widthProp] === '0px' && shadcnValues[widthProp] === '0px');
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
      const mikuiValues = mikui[target.name];
      const shadcnValues = shadcn[target.name];
      for (const prop of properties) {
        if (!isComparable(prop, mikuiValues, shadcnValues)) continue;
        const mikuiRaw = mikuiValues[prop];
        const shadcnRaw = shadcnValues[prop];
        const mikuiValue = normalizeForCompare(prop, mikuiRaw);
        const shadcnValue = normalizeForCompare(prop, shadcnRaw);
        if (!valuesMatch(mikuiValue, shadcnValue)) {
          findings.push({
            combo,
            target: target.name,
            property: prop,
            mikui: mikuiValue,
            shadcn: shadcnValue,
            mikuiRaw,
            shadcnRaw,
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
      const mikuiValues = mikui[target.name];
      const shadcnValues = shadcn[target.name];
      for (const prop of properties) {
        if (!isComparable(prop, mikuiValues, shadcnValues)) continue;
        const mikuiValue = normalizeForCompare(prop, mikuiValues[prop]);
        const shadcnValue = normalizeForCompare(prop, shadcnValues[prop]);
        const caseId = `${target.name}/${prop}`;
        if (valuesMatch(mikuiValue, shadcnValue)) {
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
export function partitionFindings(findings, knownGaps) {
  const known = [];
  const unknown = [];
  const seenKeys = new Set();
  for (const finding of findings) {
    const key = `${finding.target}/${finding.property}`;
    if (Object.hasOwn(knownGaps, key)) {
      seenKeys.add(key);
      known.push(finding);
    } else {
      unknown.push(finding);
    }
  }
  const staleKeys = Object.keys(knownGaps).filter((key) => !seenKeys.has(key));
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
