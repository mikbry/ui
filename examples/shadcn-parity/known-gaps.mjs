// #590/#411: named, still-open gaps the parity runner finds every run, keyed
// `${target}/${property}` (no combo suffix; one entry covers every theme x
// width x focus combination). Entries are removed when fixed; a stale entry
// fails the run (see compare-lib.mjs partitionFindings).
//
// #276: the re-audit added bounding boxes, font identity, opacity and
// outline longhands plus the Input Group recipe. The entries below are the
// measured mismatches of that first run, each with its cause.
export const KNOWN_GAPS = {
  "input-group-disabled-addon/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/fontWeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-addon/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/fontSize":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled-control/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled/backgroundColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-disabled/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-focus-ring/backgroundColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-focus-ring/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-focus-ring/boxShadow":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-focus-ring/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-focus-ring/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-focus-ring/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-focus-ring/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-focus-ring/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/backgroundColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderBottomColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderBottomLeftRadius":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderBottomRightRadius":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderBottomWidth":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderLeftColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderLeftWidth":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderRightColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderRightWidth":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderTopColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderTopLeftRadius":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderTopRightRadius":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/borderTopWidth":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/color":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/fontSize":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/fontWeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-action/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/fontWeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-end/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/fontWeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-addon-start/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/fontSize":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/outlineColor":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-inline-control/outlineStyle":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-inline-control/outlineWidth":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-inline-control/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline/backgroundColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline/boxShadow":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/backgroundColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderBottomColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderBottomLeftRadius":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderBottomRightRadius":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderBottomWidth":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderLeftColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderLeftWidth":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderRightColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderRightWidth":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderTopColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderTopLeftRadius":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderTopRightRadius":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/borderTopWidth":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/color":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/fontSize":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/fontWeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-action/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/fontWeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/fontWeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-start/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/bounds.width":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/bounds.x":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/fontSize":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/lineHeight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/backgroundColor":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/paddingBottom":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/paddingLeft":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/paddingRight":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/paddingTop":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "badge-default/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "badge-destructive/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "badge-ghost/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "badge-link/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "badge-outline/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "badge-secondary/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "button-default/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "button-disabled/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "button-focus-target/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "button-outline/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "card-footer-cancel (button, outline)/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "card-footer-invite (button, default)/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "input-focus-target/outlineColor":
    "mikui text-field focus recipe keeps a transparent 2px outline (forced-colors fallback); pinned shadcn uses outline-style none. Invisible except in forced-colors mode (#276 re-audit).",
  "input-focus-target/outlineStyle":
    "mikui text-field focus recipe keeps a transparent 2px outline (forced-colors fallback); pinned shadcn uses outline-style none. Invisible except in forced-colors mode (#276 re-audit).",
  "input-focus-target/outlineWidth":
    "mikui text-field focus recipe keeps a transparent 2px outline (forced-colors fallback); pinned shadcn uses outline-style none. Invisible except in forced-colors mode (#276 re-audit).",
  "scroll-item (representative)/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "toggle-group-item-1-selected (list)/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "toggle-group-item-2 (board)/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "toggle-group-item-3 (table)/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  "toggle-group-item-disabled/bounds.width":
    "Label text advance width differs by 1-4px against the pinned reference at identical font family, size and weight; cause not yet isolated (#276 re-audit).",
  // Present only on a build with the #1150 Input Group production change (the
  // textarea and disabled editors only gain the forced-colors outline there);
  // see CANDIDATE_DEPENDENT_GAPS.
  "input-group-textarea-control/outlineStyle":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-textarea-control/outlineWidth":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-textarea-control/outlineColor":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-disabled-control/outlineStyle":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-disabled-control/outlineWidth":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-disabled-control/outlineColor":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
};

/**
 * #276: gaps measured with macOS system fonts that did not reproduce on the
 * Ubuntu CI runner (PR #1147, job 152830771361: exactly these seven keys were
 * reported stale; no unlisted mismatch). Each is a font-metric effect of a
 * real, unfixed difference, not a fixture mismatch and not fixed:
 * - the `bounds.width` keys (badge-secondary/-destructive/-link, toggle-group item 1
 *   and the disabled item): the label advance width differs by 1-4 px on macOS
 *   with the same resolved font family, size and weight; the Linux fallback
 *   font gives both pages the same width.
 * - `input-group-textarea-control/(height|bounds.height)`: mikui's editor has
 *   `line-height: normal`, the pinned textarea 20px, so rows x line height
 *   differ only where the font's normal line height is not 20px (macOS: 67 vs
 *   64 px; Linux: equal).
 * Keyed by the `process.platform` that may omit them. They are still reported
 * as known gaps wherever they appear, and stale-checked on every other
 * platform (macOS must reproduce them), so this is not a global suppression.
 */
export const PLATFORM_ABSENT_GAPS = {
  'badge-destructive/bounds.width': ['linux'],
  'badge-link/bounds.width': ['linux'],
  'badge-secondary/bounds.width': ['linux'],
  'input-group-textarea-control/bounds.height': ['linux'],
  'input-group-textarea-control/height': ['linux'],
  'toggle-group-item-1-selected (list)/bounds.width': ['linux'],
  'toggle-group-item-disabled/bounds.width': ['linux'],
};

/**
 * #276: known-gap keys that exist only with the #1150 Input Group production
 * candidate (measured at 31eb2993 and c4b7bf66: 12 rows each). On the base
 * bundle they match nothing, so they are tolerated as absent instead of
 * reported stale; with the candidate they are classified as known gaps with
 * the forced-colors reason. Remove this list once #1150 lands, so stale
 * checking covers them again.
 */
export const CANDIDATE_DEPENDENT_GAPS = [
  'input-group-textarea-control/outlineStyle',
  'input-group-textarea-control/outlineWidth',
  'input-group-textarea-control/outlineColor',
  'input-group-disabled-control/outlineStyle',
  'input-group-disabled-control/outlineWidth',
  'input-group-disabled-control/outlineColor',
];

/**
 * #276: production `crates/` tree ids of Input Group candidates that carry the
 * change which produces the CANDIDATE_DEPENDENT_GAPS rows. A run whose
 * (clean) production tree is one of these must reproduce those rows: missing
 * ones are stale, not tolerated. Any other tree (the base, or an unidentified
 * or dirty one) keeps them optional. Add a candidate's tree id when its
 * artifacts are stamped, never by relabelling older artifacts.
 */
export const CANDIDATE_PRODUCTION_TREES = {
  af8bdf6a0aaafd3fecc3bc9fff690cd6bbb43281: '31eb2993dc9c2f4ae0fa1d50f395e1ed7cadfda9',
  '5342c2ad5362dcbd09dc058db525360a5726e2b2': 'c4b7bf66ab9fa108b2bda1a2abca7ad37b59820e',
  f436c96902e70dc08e654bebcdc80797f4e6bb53: 'd1bb95388816ef06d2d3d8cc9ca88522d25bc450',
};

/**
 * #276: the forced-colors outline rows are known only at the values measured
 * on the #1150 candidate (31eb2993): Mikui keeps `outline: 2px solid
 * transparent`, the pinned reference `outline-style: none` with its 3px
 * `outline-ring/50` ring colour per theme. A different Mikui value (for
 * example `dashed`) is a regression, not this gap.
 */
const OUTLINE_SCOPE = {
  outlineStyle: { mikui: ['solid'], shadcn: ['none'] },
  outlineWidth: { mikui: ['2px'], shadcn: ['3px'] },
  outlineColor: { mikui: ['rgba(0, 0, 0, 0)'], shadcn: { light: ['oklab(0.708 0 0 / 0.5)'], dark: ['oklab(0.556 0 0 / 0.5)'] } },
};
export const KNOWN_GAP_VALUE_SCOPES = Object.fromEntries(
  CANDIDATE_DEPENDENT_GAPS.map((key) => [key, { ...OUTLINE_SCOPE[key.split('/')[1]], requiresCandidate: true }]),
);
