// #590: the pre-existing, already-diagnosed-by-hand gaps `compare-computed-
// styles.mjs` (#406) finds every run, named explicitly so a future run can
// tell "a known gap, still open" from "a new regression" instead of just
// printing every mismatch undifferentiated (#590's own motivating
// complaint: gaps enumerable, not discovered by someone happening to look).
//
// Keyed by `${target}/${property}` (no `@ combo` suffix) — the same gap
// reproduces across every {theme, width, focus} combination this fixture
// captures (see README.md's "Computed-style diff workflow"), so one entry
// here covers all of them; `mikui_conformance::KnownGaps` is keyed the same
// way and tolerates a `case_id` appearing more than once in a `Report`.
//
// This is the "baseline/allowlist" half of #411: `compare-computed-
// styles.mjs` now partitions its findings against this map (`compare-
// lib.mjs`'s `partitionFindings`) and exits non-zero only on a finding
// that ISN'T listed here, so the CI job #411 wires in gates on new
// regressions without being red on day one over these 34 pre-existing
// gaps. Every entry's actual CSS fix is tracked in #647 (one consolidated
// issue per #411's "no new issues" convention, not 34 separate ones).
export const KNOWN_GAPS = {
  // button.tsx's real recipe has no explicit line-height/padding utility
  // for these targets; mikui.css's hand-matched `.btn.parity-btn` recipe
  // approximates them, close enough to look right in a screenshot but not
  // byte-identical to Tailwind's compiled values. Found by #406's first
  // run (README.md "Computed-style diff workflow").
  'button-default/lineHeight': "mikui.css's .btn line-height approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-default/paddingTop': "mikui.css's .btn vertical padding approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-default/paddingBottom': "mikui.css's .btn vertical padding approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-outline/lineHeight': "mikui.css's .btn line-height approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-outline/paddingTop': "mikui.css's .btn vertical padding approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-outline/paddingBottom': "mikui.css's .btn vertical padding approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-disabled/lineHeight': "mikui.css's .btn line-height approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-disabled/paddingTop': "mikui.css's .btn vertical padding approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-disabled/paddingBottom': "mikui.css's .btn vertical padding approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-focus-target/lineHeight': "mikui.css's .btn line-height approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-focus-target/paddingTop': "mikui.css's .btn vertical padding approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  'button-focus-target/paddingBottom': "mikui.css's .btn vertical padding approximates button.tsx's compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  // The card footer's two buttons share the same `.btn.parity-btn` recipe
  // as the button row above, so they inherit the identical gap.
  'card-footer-cancel (button, outline)/lineHeight': "shares mikui.css's .btn line-height approximation with the button row (#406's first run) — tracked in #647",
  'card-footer-cancel (button, outline)/paddingTop': "shares mikui.css's .btn vertical-padding approximation with the button row (#406's first run) — tracked in #647",
  'card-footer-cancel (button, outline)/paddingBottom': "shares mikui.css's .btn vertical-padding approximation with the button row (#406's first run) — tracked in #647",
  'card-footer-invite (button, default)/lineHeight': "shares mikui.css's .btn line-height approximation with the button row (#406's first run) — tracked in #647",
  'card-footer-invite (button, default)/paddingTop': "shares mikui.css's .btn vertical-padding approximation with the button row (#406's first run) — tracked in #647",
  'card-footer-invite (button, default)/paddingBottom': "shares mikui.css's .btn vertical-padding approximation with the button row (#406's first run) — tracked in #647",
  // Already documented in README.md's comparison table: mikui.css reads
  // `--radius` (0.625rem) directly, shadcn's real Card uses Tailwind's
  // `rounded-xl` (`--radius-xl: calc(var(--radius) * 1.4)` = 0.875rem).
  'card/borderTopLeftRadius': "Card reads --radius (0.625rem) directly instead of shadcn's rounded-xl (0.875rem) — documented in README.md's comparison table — tracked in #647",
  'card/borderTopRightRadius': "Card reads --radius (0.625rem) directly instead of shadcn's rounded-xl (0.875rem) — documented in README.md's comparison table — tracked in #647",
  'card/borderBottomRightRadius': "Card reads --radius (0.625rem) directly instead of shadcn's rounded-xl (0.875rem) — documented in README.md's comparison table — tracked in #647",
  'card/borderBottomLeftRadius': "Card reads --radius (0.625rem) directly instead of shadcn's rounded-xl (0.875rem) — documented in README.md's comparison table — tracked in #647",
  // Downstream of the line-height gaps above: a taller button/description
  // row makes the card and its header/description slots measure ~1px
  // taller overall than shadcn's.
  'card/height': "downstream of the button/description line-height approximations above (#406's first run) — tracked in #647",
  'card-header/height': "downstream of the button line-height approximation above (#406's first run) — tracked in #647",
  'card-description/height': "downstream of card-description's own line-height approximation, next entry (#406's first run) — tracked in #647",
  'card-description/lineHeight': "mikui.css's .parity-card-description line-height approximates the compiled recipe, not byte-identical (#406's first run) — tracked in #647",
  // input.tsx's real recipe (`shadow-xs`, `dark:bg-input/30`) has no
  // mikui.css equivalent yet — crates/web/styles.css's `.text-field` takes
  // no box-shadow or background-fill opinion of its own (#406's first run).
  'input-default/boxShadow': "crates/web/styles.css's .text-field has no shadow-xs equivalent (#406's first run) — tracked in #647",
  'input-default/backgroundColor': "crates/web/styles.css's .text-field has no dark:bg-input/30 fill equivalent (#406's first run) — tracked in #647",
  'input-disabled/boxShadow': "crates/web/styles.css's .text-field has no shadow-xs equivalent (#406's first run) — tracked in #647",
  'input-disabled/backgroundColor': "crates/web/styles.css's .text-field has no dark:bg-input/30 fill equivalent (#406's first run) — tracked in #647",
  'input-invalid/boxShadow': "crates/web/styles.css's .text-field has no shadow-xs equivalent (#406's first run) — tracked in #647",
  'input-invalid/backgroundColor': "crates/web/styles.css's .text-field has no dark:bg-input/30 fill equivalent (#406's first run) — tracked in #647",
  'input-focus-target/boxShadow': "crates/web/styles.css's .text-field has no shadow-xs layer alongside its focus ring (#406's first run) — tracked in #647",
  'input-focus-target/backgroundColor': "crates/web/styles.css's .text-field has no dark:bg-input/30 fill equivalent (#406's first run) — tracked in #647",
};
